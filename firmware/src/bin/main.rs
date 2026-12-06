#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::{Duration, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcConfig, AdcPin, Attenuation};
use esp_hal::clock::CpuClock;
use esp_hal::peripherals::{ADC1, GPIO36};
use esp_hal::gpio::{Input, InputConfig, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use embassy_time::Instant;
use esp_hal::delay::Delay;
use firmware::bus;
use firmware::display::{Framebuffer, St7567};
use firmware::scene::Scene;
use firmware::sound::{self, Burst, Event, ReactionTracker, SoundProcessor};
use log::{error, info, warn};

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

/// I2C clock for the display bus (see design D4: 400 kHz keeps a full frame under ~12 ms).
const I2C_FREQ_KHZ: u32 = 400;

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let mut peripherals = esp_hal::init(config);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    info!("boot ok");

    // Line check: with the internal pull-DOWN on, an idle line still reads high only if
    // something external (the module's pull-up resistors) pulls it up, i.e. the module
    // is powered and wired to that pin.
    {
        let cfg = InputConfig::default().with_pull(Pull::Down);
        let sda = Input::new(peripherals.GPIO21.reborrow(), cfg);
        let scl = Input::new(peripherals.GPIO22.reborrow(), cfg);
        Timer::after(Duration::from_millis(5)).await;
        let (sda_hi, scl_hi) = (sda.is_high(), scl.is_high());
        info!("i2c: idle lines with pull-down: SDA(GPIO21)={} SCL(GPIO22)={}",
            if sda_hi { "HIGH" } else { "low" }, if scl_hi { "HIGH" } else { "low" });
        if !(sda_hi && scl_hi) {
            warn!("i2c: no external pull-up seen on a low line - module unpowered or not wired to that pin");
        }
    }

    // Display bus: SDA = GPIO21, SCL = GPIO22 (Keyestudio KS5010 wiring).
    let mut i2c = I2c::new(
        peripherals.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(I2C_FREQ_KHZ)),
    )
    .expect("valid I2C config")
    .with_sda(peripherals.GPIO21)
    .with_scl(peripherals.GPIO22);

    let found = bus::scan(&mut i2c);
    let Some(addr) = bus::select_display(&found) else {
        no_display().await
    };
    info!("display: using I2C address 0x{addr:02X}");

    // Sound sensor: S -> io36 (ADC1 channel 0), 11 dB attenuation for the widest input range.
    let mut adc_cfg = AdcConfig::new();
    let mic_pin = adc_cfg.enable_pin(peripherals.GPIO36, Attenuation::_11dB);
    let adc = Adc::new(peripherals.ADC1, adc_cfg);
    spawner.spawn(sound_task(adc, mic_pin).unwrap());

    let mut lcd = St7567::new(i2c, addr);
    if let Err(e) = lcd.init(&mut Delay::new()) {
        error!("display: init failed: {e:?}");
        no_display().await
    }
    info!("display: init ok");

    let mut fb = Framebuffer::new();
    let mut scene = Scene::new();
    render_loop(&mut lcd, &mut fb, &mut scene).await
}

/// Target frame period: 31 ms (~32 fps) leaves margin above the 30 fps requirement.
const FRAME_PERIOD_MS: u64 = 31;
/// How often fps / flush time are logged.
const STATS_PERIOD_S: u64 = 5;

/// Optional fixed intensity for testing, set at build time:
/// `JARVIS_INTENSITY=1.0 ./flash.sh`. Unset = live sound level from the sensor.
const FORCED_INTENSITY: Option<&str> = option_env!("JARVIS_INTENSITY");

/// Clear, draw, flush at a fixed tick; log fps and average flush time every few seconds.
async fn render_loop<I: embedded_hal::i2c::I2c>(
    lcd: &mut St7567<I>,
    fb: &mut Framebuffer,
    scene: &mut Scene,
) -> ! {
    let forced = FORCED_INTENSITY.and_then(|v| v.parse::<f32>().ok());
    if let Some(v) = forced {
        info!(
            "scene: intensity forced to {v} (radius {} px, particle cap {})",
            Scene::radius(v),
            Scene::particle_cap(v)
        );
    }

    let start = Instant::now();
    let mut ticker = Ticker::every(Duration::from_millis(FRAME_PERIOD_MS));
    let mut window_start = Instant::now();
    let (mut frames, mut flush_us, mut flush_errors) = (0u32, 0u64, 0u32);
    let mut intensity_sum = 0.0f32;

    loop {
        let t = start.elapsed().as_micros() as f32 / 1_000_000.0;
        let intensity = forced.unwrap_or_else(sound::current_level);

        fb.clear_all();
        scene.draw(fb, t, intensity);
        let f0 = Instant::now();
        if lcd.flush(fb).is_err() {
            flush_errors += 1;
        }
        flush_us += f0.elapsed().as_micros();
        frames += 1;
        intensity_sum += intensity;

        let elapsed = window_start.elapsed();
        if elapsed >= Duration::from_secs(STATS_PERIOD_S) {
            let fps_x10 = u64::from(frames) * 10_000_000 / elapsed.as_micros();
            let avg_flush = flush_us / u64::from(frames);
            info!(
                "scene: {}.{} fps, flush {}.{:03} ms, intensity avg {:.2}, particles {}, i2c errors {}",
                fps_x10 / 10,
                fps_x10 % 10,
                avg_flush / 1000,
                avg_flush % 1000,
                intensity_sum / frames as f32,
                scene.live_particles(),
                flush_errors
            );
            window_start = Instant::now();
            (frames, flush_us, flush_errors) = (0, 0, 0);
            intensity_sum = 0.0;
        }

        ticker.next().await;
    }
}

/// Reads the sound sensor in bursts and publishes the level (design D2). Logs statistics
/// every few seconds (spec: sound statistics in the log) and stuck-sensor warnings.
#[embassy_executor::task]
async fn sound_task(
    mut adc: Adc<'static, ADC1<'static>, Blocking>,
    mut pin: AdcPin<GPIO36<'static>, ADC1<'static>>,
) {
    let mut proc = SoundProcessor::new();
    let mut reactions = ReactionTracker::default();
    let mut buf = [0u16; sound::BURST_SAMPLES];
    let mut last = Instant::now();
    let mut stats_start = Instant::now();
    let (mut level_sum, mut level_peak, mut updates, mut stuck_bursts) = (0.0f32, 0.0f32, 0u32, 0u32);

    loop {
        for v in buf.iter_mut() {
            // read_oneshot never fails for a configured ADC1 pin; keep 0 if it ever does.
            *v = nb::block!(adc.read_oneshot(&mut pin)).unwrap_or(0);
        }
        let now = Instant::now();
        let dt = (now - last).as_micros() as f32 / 1_000_000.0;
        last = now;

        let (level, event) = proc.update(Burst::from_samples(&buf), dt);
        sound::publish(level);
        if let Some(r) = reactions.update(level, dt) {
            if r.peak >= 0.3 {
                info!(
                    "sound: reaction peak {:.2}, rise {:.0} ms, at +0.5 s {:.0}% of peak, calm after {:.2} s",
                    r.peak,
                    r.rise_s * 1000.0,
                    r.ratio_at_half_s * 100.0,
                    r.calm_after_s
                );
            }
        }
        match event {
            Event::CalibrationDone => info!(
                "sound: calibrated, noise floor {:.1} (gate {:.1})",
                proc.floor(),
                proc.gate()
            ),
            Event::StuckStarted => warn!(
                "sound: sensor reading looks stuck (pinned high or flat) - check S/V/G wiring on io36; level forced to 0"
            ),
            Event::StuckCleared => info!("sound: sensor reading back to normal"),
            Event::None => {}
        }

        if !proc.is_calibrating() {
            level_sum += level;
            level_peak = level_peak.max(level);
            updates += 1;
            if proc.is_stuck() {
                stuck_bursts += 1;
            }
        }
        let elapsed = stats_start.elapsed();
        if elapsed >= Duration::from_secs(STATS_PERIOD_S) {
            let secs = elapsed.as_micros() as f32 / 1_000_000.0;
            info!(
                "sound: floor {:.1}, gate {:.1}, level avg {:.2} peak {:.2}, {:.0} updates/s{}",
                proc.floor(),
                proc.gate(),
                level_sum / updates.max(1) as f32,
                level_peak,
                updates as f32 / secs,
                if stuck_bursts > 0 { " (STUCK)" } else { "" }
            );
            if proc.is_stuck() {
                warn!("sound: sensor still looks stuck; level forced to 0");
            }
            stats_start = Instant::now();
            (level_sum, level_peak, updates, stuck_bursts) = (0.0, 0.0, 0, 0);
        }

        Timer::after(Duration::from_millis(sound::BURST_PERIOD_MS)).await;
    }
}

/// Safe idle state when no display answers: log the problem periodically, never panic or reset.
async fn no_display() -> ! {
    loop {
        error!("display: no I2C display found on SDA GPIO21 / SCL GPIO22 - check wiring and power");
        Timer::after(Duration::from_secs(5)).await;
    }
}

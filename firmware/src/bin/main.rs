#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

extern crate alloc;

use embassy_executor::Spawner;
use embassy_time::{Duration, Ticker, Timer};
use esp_backtrace as _;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::tcp::TcpSocket;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, Runner, Stack, StackResources};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embedded_io_async::Write as _;
use esp_hal::Blocking;
use esp_hal::rng::Rng;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Config as WifiConfig, Interface, WifiController};
use static_cell::StaticCell;
use esp_hal::analog::adc::{Adc, AdcConfig, AdcPin, Attenuation};
use esp_hal::clock::CpuClock;
use esp_hal::peripherals::{ADC1, GPIO36};
use esp_hal::gpio::{Input, InputConfig, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use embassy_time::Instant;
use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use firmware::{bus, host};
use libm::expf;
use protocol::{Decoder, Mode, Telemetry};
use firmware::matrix::Matrix;
use anim::{Frame, Scene};
use firmware::sound::{self, Burst, Event, ReactionTracker, SoundProcessor};
use log::{error, info, warn};

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

/// Wi-Fi credentials, read at build time (`flash.sh` loads them from `firmware/wifi.env`).
const SSID: Option<&str> = option_env!("SSID");
const PASSWORD: Option<&str> = option_env!("PASSWORD");

/// Telemetry samples from the render loop to the connected host (design D4).
static TELEMETRY: Channel<CriticalSectionRawMutex, Telemetry, 8> = Channel::new();
/// Bumped by each accepted host connection; an older connection closes when it changes.
static LINK_GENERATION: AtomicU32 = AtomicU32::new(0);
/// Host-link tasks listening at once, so a new connection can replace the old one.
const LINK_TASKS: usize = 2;

/// Read-only status JSON over HTTP (design D9).
const HTTP_PORT: u16 = 80;
/// HTTP sockets listening at once, so back-to-back requests aren't refused while one closes.
const HTTP_TASKS: usize = 2;
/// Latest values for the status JSON, written by the tasks that own them.
static FPS_X10: AtomicU32 = AtomicU32::new(0);
static INTENSITY_MILLI: AtomicU32 = AtomicU32::new(0);
static SOUND_RATE: AtomicU32 = AtomicU32::new(0);
/// Wi-Fi signal in dBm; `RSSI_UNKNOWN` while not connected.
static RSSI: AtomicI32 = AtomicI32::new(RSSI_UNKNOWN);
const RSSI_UNKNOWN: i32 = i32::MIN;
/// IPv4 of the connected host as a big-endian u32 (0 = none).
static HOST_IP: AtomicU32 = AtomicU32::new(0);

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

    // Heap for the Wi-Fi driver (same size and region as 0011 firmware-wifi).
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 98768);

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

    // Sound sensor: S -> io36 (ADC1 channel 0), 11 dB attenuation for the widest input range.
    let mut adc_cfg = AdcConfig::new();
    let mic_pin = adc_cfg.enable_pin(peripherals.GPIO36, Attenuation::_11dB);
    let adc = Adc::new(peripherals.ADC1, adc_cfg);
    spawner.spawn(sound_task(adc, mic_pin).unwrap());

    // Wi-Fi + host link don't depend on the display (spec: clear failure when no matrix is
    // found); the tasks start here and the animation never waits for DHCP.
    match (SSID, PASSWORD) {
        (Some(ssid), Some(password)) => {
            let controller = WifiController::new(peripherals.WIFI, Default::default())
                .expect("Wi-Fi init failed");
            let rng = Rng::new();
            let seed = (u64::from(rng.random()) << 32) | u64::from(rng.random());
            static RESOURCES: StaticCell<StackResources<6>> = StaticCell::new();
            let (stack, runner) = embassy_net::new(
                Interface::station(),
                embassy_net::Config::dhcpv4(Default::default()),
                RESOURCES.init(StackResources::new()),
                seed,
            );
            spawner.spawn(wifi_task(controller, ssid, password).unwrap());
            spawner.spawn(net_task(runner).unwrap());
            spawner.spawn(beacon_task(stack).unwrap());
            for id in 0..LINK_TASKS {
                spawner.spawn(link_task(stack, id).unwrap());
            }
            for _ in 0..HTTP_TASKS {
                spawner.spawn(http_task(stack).unwrap());
            }
        }
        _ => warn!("wifi: disabled (built without SSID/PASSWORD; add firmware/wifi.env and reflash)"),
    }

    let Some(addr) = bus::select_display(&found) else {
        no_display().await
    };
    info!("display: using I2C address 0x{addr:02X}");
    let mut matrix = Matrix::new(i2c, addr);
    if let Err(e) = matrix.init() {
        error!("display: init failed: {e:?}");
        no_display().await
    }
    info!("display: 8x8 matrix init ok");

    if MATRIX_TEST.is_some() {
        matrix_test(&mut matrix).await
    }
    let mut scene = Scene::new();
    render_loop(&mut matrix, &mut scene).await
}

/// Target frame period: 31 ms (~32 fps) leaves margin above the 30 fps requirement.
const FRAME_PERIOD_MS: u64 = 31;
/// How often fps / flush time are logged.
const STATS_PERIOD_S: u64 = 5;

/// Impulse boost decay time constant: 0.8 -> 0.05 in ~0.83 s (spec: within 1.5 s).
const IMPULSE_DECAY_S: f32 = 0.3;

/// Optional fixed intensity for testing, set at build time:
/// `JARVIS_INTENSITY=1.0 ./flash.sh`. Unset = live sound level from the sensor.
const FORCED_INTENSITY: Option<&str> = option_env!("JARVIS_INTENSITY");

/// Orientation test build (task 3.2): `JARVIS_MATRIX_TEST=1 ./flash.sh` shows only (0,0), then
/// only (7,7), then a border plus the (0,0)-(7,7) diagonal, in a loop; no animation.
const MATRIX_TEST: Option<&str> = option_env!("JARVIS_MATRIX_TEST");

async fn matrix_test<I: embedded_hal::i2c::I2c>(matrix: &mut Matrix<I>) -> ! {
    warn!("display: MATRIX TEST build - (0,0) top-left, then (7,7) bottom-right, then border + diagonal");
    let mut corner_a = Frame::default();
    corner_a.set(0, 0);
    let mut corner_b = Frame::default();
    corner_b.set(7, 7);
    let mut pattern = Frame::default();
    for k in 0..8 {
        pattern.set(k, 0);
        pattern.set(k, 7);
        pattern.set(0, k);
        pattern.set(7, k);
        pattern.set(k, k);
    }
    loop {
        for (name, f) in [("(0,0)", &corner_a), ("(7,7)", &corner_b), ("border + diagonal", &pattern)] {
            info!("display: test pattern {name}");
            let _ = matrix.present(f, 8);
            Timer::after(Duration::from_secs(3)).await;
        }
    }
}

/// Clear, draw, flush at a fixed tick; log fps and average flush time every few seconds.
async fn render_loop<I: embedded_hal::i2c::I2c>(matrix: &mut Matrix<I>, scene: &mut Scene) -> ! {
    let forced = FORCED_INTENSITY.and_then(|v| v.parse::<f32>().ok());
    if let Some(v) = forced {
        info!("scene: intensity forced to {v} (brightness {})", anim::brightness(v));
    }
    let mut frame = Frame::default();
    let mut style = host::style();
    info!("scene: style {}", style.name());

    let start = Instant::now();
    let mut last_t = 0.0f32;
    let mut boost = 0.0f32;
    let mut host_connected = false;
    let mut ticker = Ticker::every(Duration::from_millis(FRAME_PERIOD_MS));
    let mut window_start = Instant::now();
    let (mut frames, mut flush_us, mut flush_errors) = (0u32, 0u64, 0u32);
    let mut intensity_sum = 0.0f32;

    loop {
        let t = start.elapsed().as_micros() as f32 / 1_000_000.0;
        let dt = t - last_t;
        last_t = t;
        let now_ms = Instant::now().as_millis() as u32;

        // Host link watchdog (spec: heartbeat and fallback to Auto).
        let connected = host::ms_since_last_rx(now_ms).is_some_and(|ms| ms <= protocol::HOST_TIMEOUT_MS);
        if connected != host_connected {
            host_connected = connected;
            if connected {
                info!("link: host connected");
            } else {
                let was = host::mode();
                host::set_mode(Mode::Auto);
                warn!("link: host link lost (no frames for {} ms), mode {:?} -> Auto", protocol::HOST_TIMEOUT_MS, was);
            }
        }

        // Intensity mixing (design D5): mode base + decaying impulse boost.
        let sound_level = sound::current_level();
        let mode = host::mode();
        let intensity = match forced {
            Some(f) => f,
            None => {
                boost = (boost * expf(-dt / IMPULSE_DECAY_S) + host::take_impulse()).min(1.0);
                let base = match mode {
                    Mode::Manual => host::manual_level(),
                    Mode::Auto => sound_level,
                };
                (base + boost).clamp(0.0, 1.0)
            }
        };

        // Telemetry for the agent's graph (spec: telemetry), once per frame. Never blocks:
        // dropped when no host is connected or the link task is behind.
        let raw_peak = sound::take_raw_peak(); // taken every frame so it never goes stale
        if host_connected {
            let _ = TELEMETRY.try_send(Telemetry {
                sound: protocol::level_to_milli(sound_level),
                intensity: protocol::level_to_milli(intensity),
                mode,
                raw: raw_peak,
            });
        }

        let now_style = host::style();
        if now_style != style {
            style = now_style;
            info!("scene: style {}", style.name());
        }
        scene.draw(&mut frame, dt, intensity, style);
        let f0 = Instant::now();
        if matrix.present(&frame, scene.brightness(intensity, style)).is_err() {
            flush_errors += 1;
        }
        flush_us += f0.elapsed().as_micros();
        frames += 1;
        INTENSITY_MILLI.store(u32::from(protocol::level_to_milli(intensity)), Ordering::Relaxed);
        intensity_sum += intensity;

        let elapsed = window_start.elapsed();
        if elapsed >= Duration::from_secs(STATS_PERIOD_S) {
            let fps_x10 = u64::from(frames) * 10_000_000 / elapsed.as_micros();
            let avg_flush = flush_us / u64::from(frames);
            FPS_X10.store(fps_x10 as u32, Ordering::Relaxed);
            info!(
                "scene: {}.{} fps, flush {}.{:03} ms, intensity avg {:.2}, style {}, lit {}, i2c errors {}",
                fps_x10 / 10,
                fps_x10 % 10,
                avg_flush / 1000,
                avg_flush % 1000,
                intensity_sum / frames as f32,
                style.name(),
                frame.count(),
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
        sound::publish_raw(proc.raw());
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
            SOUND_RATE.store((updates as f32 / secs + 0.5) as u32, Ordering::Relaxed);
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

/// Joins the configured network and rejoins whenever it drops (from 0011 firmware-wifi).
#[embassy_executor::task]
async fn wifi_task(mut controller: WifiController<'static>, ssid: &'static str, password: &'static str) {
    let auth = if password.is_empty() {
        AuthenticationMethodConfig::Open
    } else {
        AuthenticationMethodConfig::Wpa2Personal(password.try_into().expect("Wi-Fi password too long"))
    };
    let config = WifiConfig::Station(
        StationConfig::default()
            .with_ssid(ssid.try_into().expect("SSID too long"))
            .with_authentication(auth),
    );
    controller.set_config(&config).expect("invalid Wi-Fi config");
    loop {
        info!("wifi: connecting to \"{}\"...", ssid);
        match controller.connect_async().await {
            Ok(_) => {
                info!("wifi: connected");
                // Wait for a disconnect, refreshing the signal strength for the status JSON.
                loop {
                    if let Ok(rssi) = controller.rssi() {
                        RSSI.store(rssi, Ordering::Relaxed);
                    }
                    match select(controller.wait_for_disconnect_async(), Timer::after(Duration::from_secs(2))).await {
                        Either::First(_) => break,
                        Either::Second(()) => {}
                    }
                }
                RSSI.store(RSSI_UNKNOWN, Ordering::Relaxed);
                warn!("wifi: disconnected");
            }
            Err(e) => warn!("wifi: can't connect: {:?}", e),
        }
        Timer::after(Duration::from_secs(3)).await;
    }
}

#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

/// Logs the IP when the network comes up and broadcasts the discovery beacon every second
/// (spec: discovery beacon).
#[embassy_executor::task]
async fn beacon_task(stack: Stack<'static>) {
    let mut beacon = [0u8; protocol::BEACON_MAX];
    let n = protocol::format_beacon(protocol::LINK_PORT, &mut beacon);
    let (mut rx_meta, mut tx_meta) = ([PacketMetadata::EMPTY; 1], [PacketMetadata::EMPTY; 2]);
    let (mut rx_buf, mut tx_buf) = ([0u8; 16], [0u8; 64]);
    loop {
        stack.wait_config_up().await;
        let Some(cfg) = stack.config_v4() else { continue };
        let target = cfg.address.broadcast().unwrap_or(core::net::Ipv4Addr::BROADCAST);
        info!("wifi: IP {} - host link on TCP {}, beacon to {}:{}", cfg.address.address(), protocol::LINK_PORT, target, protocol::BEACON_PORT);
        let mut sock = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
        if let Err(e) = sock.bind(0) {
            warn!("beacon: bind failed: {e:?}");
            Timer::after(Duration::from_secs(1)).await;
            continue;
        }
        let to = IpEndpoint::new(IpAddress::Ipv4(target), protocol::BEACON_PORT);
        while stack.is_config_up() {
            if let Err(e) = sock.send_to(&beacon[..n], to).await {
                warn!("beacon: send failed: {e:?}");
            }
            Timer::after(Duration::from_secs(1)).await;
        }
        warn!("wifi: network down, beacon paused");
    }
}

/// Host link over TCP (design D4): accepts the agent, applies its command frames and streams
/// telemetry back. Two of these listen, and the newest connection wins.
#[embassy_executor::task(pool_size = LINK_TASKS)]
async fn link_task(stack: Stack<'static>, id: usize) {
    let mut rx_buf = [0u8; 256];
    let mut tx_buf = [0u8; 1024];
    loop {
        stack.wait_config_up().await;
        let mut sock = TcpSocket::new(stack, &mut rx_buf, &mut tx_buf);
        sock.set_timeout(Some(Duration::from_millis(u64::from(protocol::HOST_TIMEOUT_MS))));
        if let Err(e) = sock.accept(protocol::LINK_PORT).await {
            warn!("link[{id}]: accept failed: {e:?}");
            Timer::after(Duration::from_secs(1)).await;
            continue;
        }
        let generation = LINK_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        info!("link[{id}]: host connected from {:?}", sock.remote_endpoint());
        if let Some(IpEndpoint { addr: IpAddress::Ipv4(ip), .. }) = sock.remote_endpoint() {
            HOST_IP.store(u32::from(ip), Ordering::Relaxed);
        }
        while TELEMETRY.try_receive().is_ok() {} // drop stale samples
        serve_host(&mut sock, generation).await;
        sock.abort();
        let _ = sock.flush().await;
        host::link_closed(Instant::now().as_millis() as u32);
        if LINK_GENERATION.load(Ordering::Relaxed) == generation {
            HOST_IP.store(0, Ordering::Relaxed);
        }
        info!("link[{id}]: host disconnected");
    }
}

async fn serve_host(sock: &mut TcpSocket<'_>, generation: u32) {
    let mut decoder = Decoder::new();
    let mut buf = [0u8; 64];
    let mut line = [0u8; protocol::TELEMETRY_MAX];
    let (mut bad, mut last_warn) = (0u32, None::<Instant>);
    loop {
        if LINK_GENERATION.load(Ordering::Relaxed) != generation {
            info!("link: replaced by a newer host connection");
            return;
        }
        match select3(sock.read(&mut buf), TELEMETRY.receive(), Timer::after(Duration::from_millis(200))).await {
            Either3::First(Ok(0)) | Either3::First(Err(_)) => return,
            Either3::First(Ok(n)) => {
                let now_ms = Instant::now().as_millis() as u32;
                for &b in &buf[..n] {
                    match decoder.push(b) {
                        Some(Ok(cmd)) => host::apply(cmd, now_ms),
                        Some(Err(_)) => bad += 1,
                        None => {}
                    }
                }
                if bad > 0 && last_warn.is_none_or(|w| w.elapsed() >= Duration::from_secs(1)) {
                    warn!("link: ignored {bad} malformed frame(s) from the host");
                    bad = 0;
                    last_warn = Some(Instant::now());
                }
            }
            Either3::Second(t) => {
                let n = protocol::format_telemetry(t, &mut line);
                if sock.write_all(&line[..n]).await.is_err() {
                    return;
                }
            }
            Either3::Third(()) => {}
        }
    }
}

/// Read-only status JSON over HTTP (design D9): one request at a time, then close.
#[embassy_executor::task(pool_size = HTTP_TASKS)]
async fn http_task(stack: Stack<'static>) {
    let mut rx_buf = [0u8; 512];
    let mut tx_buf = [0u8; 1024];
    let mut req = [0u8; 512];
    loop {
        stack.wait_config_up().await;
        let mut sock = TcpSocket::new(stack, &mut rx_buf, &mut tx_buf);
        sock.set_timeout(Some(Duration::from_secs(3)));
        if let Err(e) = sock.accept(HTTP_PORT).await {
            warn!("http: accept failed: {e:?}");
            Timer::after(Duration::from_secs(1)).await;
            continue;
        }
        // Read up to the end of the headers (or a full buffer).
        let mut n = 0;
        while n < req.len() {
            match sock.read(&mut req[n..]).await {
                Ok(0) | Err(_) => break,
                Ok(k) => n += k,
            }
            if req[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let first = req[..n].split(|&b| b == b'\r' || b == b'\n').next().unwrap_or(&[]);
        let mut parts = first.split(|&b| b == b' ');
        let (method, path) = (parts.next().unwrap_or(&[]), parts.next().unwrap_or(&[]));
        let path = path.split(|&b| b == b'?').next().unwrap_or(&[]);
        let (status, body) = match (method, path) {
            (b"GET", b"/" | b"/info") => ("200 OK", status_json(stack)),
            (b"GET", _) => ("404 Not Found", alloc::string::String::from("{\"error\":\"not found\",\"try\":\"/info\"}")),
            _ => ("405 Method Not Allowed", alloc::string::String::from("{\"error\":\"method not allowed\"}")),
        };
        let head = alloc::format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\n\
             Cache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        if sock.write_all(head.as_bytes()).await.is_ok() && sock.write_all(body.as_bytes()).await.is_ok() {
            let _ = sock.flush().await;
        }
        // Graceful close (FIN acked or 300 ms), then free the socket right away for the next client.
        sock.close();
        let _ = embassy_time::with_timeout(Duration::from_millis(300), sock.flush()).await;
        sock.abort();
    }
}

/// The board's status as JSON (design D9). Never includes the Wi-Fi password.
fn status_json(stack: Stack<'static>) -> alloc::string::String {
    use alloc::string::ToString;
    let opt = |v: Option<alloc::string::String>| v.map_or("null".to_string(), |s| alloc::format!("\"{s}\""));
    let cfg = stack.config_v4();
    let ip = cfg.as_ref().map(|c| c.address.address().to_string());
    let prefix = cfg.as_ref().map_or("null".to_string(), |c| c.address.prefix_len().to_string());
    let gateway = cfg.as_ref().and_then(|c| c.gateway).map(|g| g.to_string());
    let mac = match stack.hardware_address() {
        embassy_net::HardwareAddress::Ethernet(m) => {
            let b = m.0;
            Some(alloc::format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", b[0], b[1], b[2], b[3], b[4], b[5]))
        }
        #[allow(unreachable_patterns)]
        _ => None,
    };
    let rssi = RSSI.load(Ordering::Relaxed);
    let rssi = if rssi == RSSI_UNKNOWN { "null".to_string() } else { rssi.to_string() };
    let fps = FPS_X10.load(Ordering::Relaxed);
    let host_ip = HOST_IP.load(Ordering::Relaxed);
    let host = (host_ip != 0).then(|| core::net::Ipv4Addr::from(host_ip).to_string());
    let host_connected = host::ms_since_last_rx(Instant::now().as_millis() as u32)
        .is_some_and(|ms| ms <= protocol::HOST_TIMEOUT_MS);
    let mode = if host::mode() == Mode::Manual { "manual" } else { "auto" };
    // The SSID comes from our own build config; escape quotes/backslashes just in case.
    let ssid = SSID.map(|s| s.replace('\\', "\\\\").replace('"', "\\\""));
    alloc::format!(
        "{{\"name\":\"jarvis\",\"firmware\":\"{}\",\"ip\":{},\"prefix\":{},\"gateway\":{},\"mac\":{},\
         \"ssid\":{},\"rssi\":{},\"uptime_s\":{},\"heap_free\":{},\"heap_used\":{},\"fps\":{}.{},\
         \"sound_rate\":{},\"mode\":\"{}\",\"style\":\"{}\",\"intensity\":{:.3},\"sound\":{:.3},\
         \"host_connected\":{},\"host\":{},\"link_port\":{},\"http_port\":{}}}",
        env!("CARGO_PKG_VERSION"),
        opt(ip),
        prefix,
        opt(gateway),
        opt(mac),
        opt(ssid),
        rssi,
        Instant::now().as_secs(),
        esp_alloc::HEAP.free(),
        esp_alloc::HEAP.used(),
        fps / 10,
        fps % 10,
        SOUND_RATE.load(Ordering::Relaxed),
        mode,
        host::style().name(),
        INTENSITY_MILLI.load(Ordering::Relaxed) as f32 / 1000.0,
        sound::current_level(),
        host_connected,
        opt(host),
        protocol::LINK_PORT,
        HTTP_PORT,
    )
}

/// Safe idle state when no display answers: log the problem periodically, never panic or reset.
async fn no_display() -> ! {
    loop {
        error!("display: no I2C display found on SDA GPIO21 / SCL GPIO22 - check wiring and power");
        Timer::after(Duration::from_secs(5)).await;
    }
}

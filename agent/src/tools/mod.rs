//! Tools (change `agent-tools-roku`, design D1-D3): integrations defined in code. Each tool
//! declares its actions and the parameters a connection needs; patterns store a `Connection`
//! (tool + action + parameter values) in `patterns.json` and run it when they fire.
//!
//! To add a tool: write a module implementing [`Tool`] and list it in [`Registry::builtin`].
//! The page renders its actions and parameters from the catalog, so it needs no change.

pub mod roku;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Parameter values of a connection, by parameter id.
pub type Params = BTreeMap<String, String>;

pub struct ActionDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Extra parameters of this action only (e.g. the app for "open app").
    pub params: &'static [ParamDef],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// An IPv4 address, e.g. `192.168.0.50`.
    Ipv4,
    /// An app id: 1-64 characters from `[A-Za-z0-9._-]` (e.g. Roku `837`, `tvinput.hdmi1`).
    AppId,
    /// Yes/no, stored as `true` / `false` (a checkbox in the page).
    Bool,
}

impl ParamKind {
    fn name(self) -> &'static str {
        match self {
            ParamKind::Ipv4 => "ipv4",
            ParamKind::AppId => "app",
            ParamKind::Bool => "bool",
        }
    }

    fn validate(self, label: &str, value: &str) -> Result<String, String> {
        let v = value.trim();
        match self {
            ParamKind::Ipv4 => v
                .parse::<Ipv4Addr>()
                .map(|ip| ip.to_string())
                .map_err(|_| format!("{label}: {v:?} no es una IP válida (ej. 192.168.0.50)")),
            ParamKind::AppId => {
                let ok = (1..=64).contains(&v.len())
                    && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
                if ok { Ok(v.to_string()) } else { Err(format!("{label}: {v:?} no es un id de app válido")) }
            }
            ParamKind::Bool => match v.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "si" | "sí" | "yes" => Ok("true".into()),
                "false" | "0" | "off" | "no" => Ok("false".into()),
                _ => Err(format!("{label}: {v:?} debe ser sí o no")),
            },
        }
    }
}

pub struct ParamDef {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: ParamKind,
    /// The tool can list values for it ([`Tool::choices`]), e.g. the apps on the TV.
    pub choices: bool,
    /// Value used when the connection doesn't have one (None = required).
    pub default: Option<&'static str>,
}

impl ParamDef {
    fn json(&self) -> Value {
        json!({"id": self.id, "label": self.label, "kind": self.kind.name(), "choices": self.choices, "default": self.default})
    }
}

/// A tool. Every method that talks to a device is blocking: the agent calls it from
/// `spawn_blocking` with a timeout.
pub trait Tool: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn actions(&self) -> &'static [ActionDef];
    fn params(&self) -> &'static [ParamDef];
    /// Runs `action` (already validated) with validated `params`; Ok carries a short note.
    fn run(&self, action: &str, params: &Params) -> Result<String, String>;
    /// Device status for these parameters, if the tool has one.
    fn status(&self, _params: &Params) -> Option<Value> {
        None
    }
    /// Whether [`Tool::discover`] is available.
    fn can_discover(&self) -> bool {
        false
    }
    /// Devices found on the network, each a JSON object whose keys include parameter ids.
    fn discover(&self) -> Vec<Value> {
        Vec::new()
    }
    /// Values for a parameter with `choices`, read from the device given the other `params`:
    /// a list of `{"value", "label"}`.
    fn choices(&self, param: &str, _params: &Params) -> Result<Vec<Value>, String> {
        Err(format!("{} no ofrece opciones para {param:?}", self.name()))
    }
}

/// How a pattern relates to a tool: saved with the pattern (design D2).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Connection {
    pub tool: String,
    pub action: String,
    #[serde(default)]
    pub params: Params,
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

/// The tools built into the agent.
pub struct Registry {
    tools: Vec<Box<dyn Tool>>,
}

impl Registry {
    pub fn builtin() -> Self {
        Self::new(vec![Box::new(roku::RokuTv::default())])
    }

    pub fn new(tools: Vec<Box<dyn Tool>>) -> Self {
        Self { tools }
    }

    pub fn get(&self, id: &str) -> Option<&dyn Tool> {
        self.tools.iter().find(|t| t.id() == id).map(|t| t.as_ref())
    }

    /// `{"t":"tools","list":[...]}` for the page.
    pub fn catalog_json(&self) -> String {
        let list: Vec<_> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "id": t.id(), "name": t.name(),
                    "actions": t.actions().iter().map(|a| json!({
                        "id": a.id, "name": a.name, "params": a.params.iter().map(ParamDef::json).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                    "params": t.params().iter().map(ParamDef::json).collect::<Vec<_>>(),
                    "discover": t.can_discover(),
                })
            })
            .collect();
        json!({"t": "tools", "list": list}).to_string()
    }

    /// Checks a connection against the catalog: the tool and action exist and every parameter
    /// of the tool and of the action is present and valid. Returns it cleaned (trimmed values,
    /// unknown params dropped).
    pub fn validate(&self, c: &Connection) -> Result<Connection, String> {
        let tool = self.get(&c.tool).ok_or_else(|| format!("herramienta desconocida: {:?}", c.tool))?;
        let action = tool
            .actions()
            .iter()
            .find(|a| a.id == c.action)
            .ok_or_else(|| format!("{} no tiene la acción {:?}", tool.name(), c.action))?;
        let mut params = Params::new();
        for p in tool.params().iter().chain(action.params) {
            let v = c.params.get(p.id).map(String::as_str).filter(|v| !v.trim().is_empty()).or(p.default).unwrap_or("");
            if v.trim().is_empty() {
                return Err(format!("{}: falta {}", tool.name(), p.label));
            }
            params.insert(p.id.to_string(), p.kind.validate(p.label, v)?);
        }
        Ok(Connection { tool: c.tool.clone(), action: c.action.clone(), params })
    }

    /// Validates and runs a stored connection (blocking).
    pub fn run(&self, c: &Connection) -> Result<String, String> {
        let c = self.validate(c)?;
        self.get(&c.tool).expect("validated").run(&c.action, &c.params)
    }

    /// Display name of an action, e.g. "Roku TV · Alternar" or "Roku TV · Abrir app 837".
    pub fn label(&self, c: &Connection) -> String {
        match self.get(&c.tool) {
            Some(t) => match t.actions().iter().find(|a| a.id == c.action) {
                Some(a) => {
                    // Shown: values of the action's own params; a yes/no only when it's "no".
                    let extra: Vec<String> = a
                        .params
                        .iter()
                        .filter_map(|p| match (p.kind, c.params.get(p.id).map(String::as_str)) {
                            (ParamKind::Bool, Some("false")) => Some(format!("(no: {})", lower_first(p.label))),
                            (ParamKind::Bool, _) | (_, None) => None,
                            (_, Some(v)) => Some(v.to_string()),
                        })
                        .collect();
                    let extra = if extra.is_empty() { String::new() } else { format!(" {}", extra.join(" ")) };
                    format!("{} · {}{extra}", t.name(), a.name)
                }
                None => format!("{} · {} (desconocida)", t.name(), c.action),
            },
            None => format!("{} · {} (desconocida)", c.tool, c.action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(tool: &str, action: &str, ip: Option<&str>) -> Connection {
        let mut params = Params::new();
        if let Some(ip) = ip {
            params.insert("ip".into(), ip.into());
        }
        Connection { tool: tool.into(), action: action.into(), params }
    }

    #[test]
    fn catalog_lists_roku() {
        let cat: Value = serde_json::from_str(&Registry::builtin().catalog_json()).unwrap();
        let roku = &cat["list"][0];
        assert_eq!(roku["id"], "roku-tv-connection");
        let actions: Vec<_> = roku["actions"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
        assert_eq!(actions, ["on", "off", "toggle", "launch"]);
        assert_eq!(roku["actions"][3]["params"][0]["id"], "app");
        assert_eq!(roku["actions"][3]["params"][0]["choices"], true);
        assert_eq!(roku["params"][0]["id"], "ip");
        assert_eq!(roku["params"][0]["kind"], "ipv4");
        assert_eq!(roku["discover"], true);
    }

    #[test]
    fn validation() {
        let r = Registry::builtin();
        let ok = r.validate(&conn("roku-tv-connection", "toggle", Some(" 192.168.0.50 "))).unwrap();
        assert_eq!(ok.params["ip"], "192.168.0.50");
        assert!(r.validate(&conn("roku-tv-connection", "toggle", Some("abc"))).unwrap_err().contains("IP"));
        assert!(r.validate(&conn("roku-tv-connection", "toggle", None)).unwrap_err().contains("falta"));
        assert!(r.validate(&conn("roku-tv-connection", "volume", Some("1.2.3.4"))).is_err());
        assert!(r.validate(&conn("lamp", "on", Some("1.2.3.4"))).unwrap_err().contains("desconocida"));
    }

    #[test]
    fn action_params() {
        let r = Registry::builtin();
        let mut c = conn("roku-tv-connection", "launch", Some("10.0.0.2"));
        assert!(r.validate(&c).unwrap_err().contains("falta"));
        c.params.insert("app".into(), "837".into());
        let ok = r.validate(&c).unwrap();
        assert_eq!(ok.params.len(), 3);
        assert_eq!(ok.params["when_off"], "true"); // default for connections saved without it
        assert_eq!(r.label(&ok), "Roku TV · Abrir app 837");
        c.params.insert("when_off".into(), "no".into());
        let ok = r.validate(&c).unwrap();
        assert_eq!(ok.params["when_off"], "false");
        assert!(r.label(&ok).starts_with("Roku TV · Abrir app 837 (no: "));
        c.params.insert("when_off".into(), "maybe".into());
        assert!(r.validate(&c).unwrap_err().contains("sí o no"));
        c.params.remove("when_off");
        c.params.insert("app".into(), "../x y".into());
        assert!(r.validate(&c).unwrap_err().contains("id de app"));
        // the app is dropped from actions that don't take it
        let mut on = conn("roku-tv-connection", "on", Some("10.0.0.2"));
        on.params.insert("app".into(), "837".into());
        assert_eq!(r.validate(&on).unwrap().params.len(), 1);
    }

    #[test]
    fn unknown_params_dropped() {
        let mut c = conn("roku-tv-connection", "on", Some("10.0.0.2"));
        c.params.insert("extra".into(), "x".into());
        let ok = Registry::builtin().validate(&c).unwrap();
        assert_eq!(ok.params.len(), 1);
    }

    #[test]
    fn labels() {
        let r = Registry::builtin();
        assert_eq!(r.label(&conn("roku-tv-connection", "toggle", None)), "Roku TV · Alternar");
        assert!(r.label(&conn("lamp", "on", None)).contains("desconocida"));
    }
}

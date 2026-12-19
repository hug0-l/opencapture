//! Group Portal model: capture groups (name, portal address, port, users/roles) persisted
//! in engine state for `GET/POST/PUT/DELETE /api/groups` (cleanroom-spec/30 §4, LC-ADMIN-01).
use serde_json::{json, Value};

/// Default Group Portal websocket port (documented 8084).
pub const DEFAULT_GROUP_PORT: u16 = 8084;

/// Roles documented for Live Capture / Source Manager users (view, edit, manage).
pub const GROUP_ROLES: [&str; 4] = ["Administrator", "Operator", "Scheduler", "Monitor"];
/// Role assigned to a plain-string user entry.
pub const DEFAULT_GROUP_ROLE: &str = "Operator";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupUser {
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub users: Vec<GroupUser>,
    /// Extra servers assigned to the group (Group Details > Extra Servers).
    pub extra_servers: Vec<String>,
    /// Inactive specifications recorded on the group (Group Details > Inactive Specifications).
    pub inactive_specifications: Vec<String>,
    /// Connection probe mode: `auto` (HTTP /health -> WebSocket /live/Test -> TCP), `tcp`, `http` or `websocket`.
    pub probe_mode: String,
    /// Background probe polling interval in seconds (0 disables periodic polling).
    pub probe_interval_secs: u32,
}

/// Parse an optional string array (`extra_servers`, `inactive_specifications`): trimmed,
/// non-empty, at most 64 unique entries without control characters.
pub fn parse_string_list(v: &Value, label: &str) -> Result<Vec<String>, String> {
    let arr = v.as_array().ok_or_else(|| invalid(format!("{label} must be an array of strings")))?;
    if arr.len() > 64 {
        return Err(invalid(format!("{label} accepts at most 64 entries")));
    }
    let mut out: Vec<String> = Vec::new();
    for entry in arr {
        let s = entry.as_str().ok_or_else(|| invalid(format!("{label} entries must be strings")))?;
        let t = s.trim();
        if t.is_empty() {
            return Err(invalid(format!("{label} entries must not be empty")));
        }
        if t.chars().count() > 200 || t.chars().any(|c| c.is_control()) {
            return Err(invalid(format!("{label} entries must be at most 200 characters without control characters")));
        }
        if out.iter().any(|x| x == t) {
            return Err(invalid(format!("duplicate {label} entry '{t}'")));
        }
        out.push(t.to_string());
    }
    Ok(out)
}

fn invalid(msg: impl Into<String>) -> String {
    msg.into()
}

/// Validate a group as a whole (name, address, port, unique users and documented roles).
pub fn validate_group(group: &Group) -> Result<(), String> {
    let name = group.name.trim();
    if name.is_empty() {
        return Err(invalid("group name is required"));
    }
    if name.chars().count() > 120 {
        return Err(invalid("group name must be at most 120 characters"));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(invalid("group name must not contain control characters"));
    }
    let address = group.address.trim();
    if address.is_empty() {
        return Err(invalid("group address is required"));
    }
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid("group address must not contain whitespace"));
    }
    if group.port == 0 {
        return Err(invalid("group port must be 1..=65535"));
    }
    let mut seen: Vec<&str> = Vec::new();
    for user in &group.users {
        let uname = user.name.trim();
        if uname.is_empty() {
            return Err(invalid("user name is required"));
        }
        if uname.chars().any(|c| c.is_control()) {
            return Err(invalid("user name must not contain control characters"));
        }
        if seen.contains(&uname) {
            return Err(invalid(format!("duplicate user '{uname}'")));
        }
        seen.push(uname);
        if !GROUP_ROLES.contains(&user.role.as_str()) {
            return Err(invalid(format!(
                "unknown role '{}' for user '{uname}' (expected one of {GROUP_ROLES:?})",
                user.role
            )));
        }
    }
    Ok(())
}

/// Parse a `users` JSON value: an array whose entries are either objects
/// `{"name": "...", "role": "..."}` (role defaults to Operator) or plain user-name strings.
pub fn parse_users(v: &Value) -> Result<Vec<GroupUser>, String> {
    let arr = v.as_array().ok_or_else(|| invalid("users must be an array"))?;
    let mut out = Vec::new();
    for entry in arr {
        match entry {
            Value::String(s) => {
                let name = s.trim().to_string();
                if name.is_empty() {
                    return Err(invalid("user name is required"));
                }
                out.push(GroupUser { name, role: DEFAULT_GROUP_ROLE.to_string() });
            }
            Value::Object(o) => {
                let name = match o.get("name") {
                    Some(Value::String(s)) => s.trim().to_string(),
                    Some(_) => return Err(invalid("user name must be a string")),
                    None => return Err(invalid("user name is required")),
                };
                let role = match o.get("role") {
                    None | Some(Value::Null) => DEFAULT_GROUP_ROLE.to_string(),
                    Some(Value::String(s)) => s.trim().to_string(),
                    Some(_) => return Err(invalid("user role must be a string")),
                };
                out.push(GroupUser { name, role });
            }
            _ => return Err(invalid("each user must be a {\"name\",\"role\"} object or a user-name string")),
        }
    }
    Ok(out)
}

impl Group {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "address": self.address,
            "port": self.port,
            "users": self.users.iter().map(|u| json!({"name": u.name, "role": u.role})).collect::<Vec<_>>(),
            "extra_servers": self.extra_servers,
            "inactive_specifications": self.inactive_specifications,
            "probe_mode": self.probe_mode,
            "probe_interval_secs": self.probe_interval_secs,
            "poll_interval_secs": self.probe_interval_secs,
        })
    }

    fn parse_user_body(v: &Value, require_role: bool) -> Result<(String, Option<String>), String> {
        let o = v.as_object().ok_or_else(|| invalid("user body must be a JSON object"))?;
        let name = match o.get("name") {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(_) => return Err(invalid("user name must be a string")),
            None => return Err(invalid("user name is required")),
        };
        if name.is_empty() {
            return Err(invalid("user name is required"));
        }
        if name.chars().any(|c| c.is_control()) {
            return Err(invalid("user name must not contain control characters"));
        }
        let role = match o.get("role") {
            None | Some(Value::Null) => {
                if require_role { None } else { Some(DEFAULT_GROUP_ROLE.to_string()) }
            }
            Some(Value::String(s)) => Some(s.trim().to_string()),
            Some(_) => return Err(invalid("user role must be a string")),
        };
        if let Some(r) = &role {
            if !GROUP_ROLES.contains(&r.as_str()) {
                return Err(invalid(format!(
                    "unknown role '{r}' for user '{name}' (expected one of {GROUP_ROLES:?})"
                )));
            }
        }
        Ok((name, role))
    }

    /// Add a user (`{"name": "...", "role": "..."}`; role defaults to Operator).
    pub fn add_user(&mut self, v: &Value) -> Result<GroupUser, String> {
        let (name, role) = Self::parse_user_body(v, false)?;
        let role = role.unwrap_or_else(|| DEFAULT_GROUP_ROLE.to_string());
        if self.users.iter().any(|u| u.name == name) {
            return Err(format!("user '{name}' already exists in group '{}'", self.name));
        }
        self.users.push(GroupUser { name, role });
        validate_group(self)?;
        Ok(self.users.last().cloned().unwrap())
    }

    /// Update a user selected by current `name`; body may contain a new `name` and/or `role`.
    pub fn update_user(&mut self, current: &str, v: &Value) -> Result<GroupUser, String> {
        let current = current.trim();
        let Some(pos) = self.users.iter().position(|u| u.name == current) else {
            return Err(format!("user '{current}' not found"));
        };
        let o = v.as_object().ok_or_else(|| invalid("user body must be a JSON object"))?;
        if let Some(extra) = o.keys().find(|k| !matches!(k.as_str(), "name" | "role")) {
            return Err(invalid(format!("unknown user field '{extra}'")));
        }
        let mut next = self.users[pos].clone();
        if let Some(v) = o.get("name") {
            let new_name = v.as_str().map(str::trim).ok_or_else(|| invalid("user name must be a string"))?;
            if new_name.is_empty() {
                return Err(invalid("user name is required"));
            }
            if new_name.chars().any(|c| c.is_control()) {
                return Err(invalid("user name must not contain control characters"));
            }
            if self.users.iter().enumerate().any(|(i, u)| i != pos && u.name == new_name) {
                return Err(format!("user '{new_name}' already exists in group '{}'", self.name));
            }
            next.name = new_name.to_string();
        }
        if let Some(v) = o.get("role") {
            let role = v.as_str().map(str::trim).ok_or_else(|| invalid("user role must be a string"))?;
            if !GROUP_ROLES.contains(&role) {
                return Err(invalid(format!(
                    "unknown role '{role}' for user '{}' (expected one of {GROUP_ROLES:?})", next.name
                )));
            }
            next.role = role.to_string();
        }
        if o.is_empty() {
            return Err(invalid("user update must set name or role"));
        }
        self.users[pos] = next.clone();
        validate_group(self)?;
        Ok(next)
    }

    /// Remove a user by name.
    pub fn remove_user(&mut self, name: &str) -> Result<GroupUser, String> {
        let name = name.trim();
        let Some(pos) = self.users.iter().position(|u| u.name == name) else {
            return Err(format!("user '{name}' not found"));
        };
        Ok(self.users.remove(pos))
    }
}

/// Parse a complete group document for creation (`id` is assigned by the engine).
pub fn parse_group(v: &Value, id: u32) -> Result<Group, String> {
    let o = v.as_object().ok_or_else(|| invalid("group must be a JSON object"))?;
    let name = match o.get("name") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(_) => return Err(invalid("group name must be a string")),
        None => return Err(invalid("group name is required")),
    };
    let address = match o.get("address") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(_) => return Err(invalid("group address must be a string")),
        None => return Err(invalid("group address is required")),
    };
    let port = match o.get("port") {
        None | Some(Value::Null) => DEFAULT_GROUP_PORT,
        Some(p) => match p.as_u64().and_then(|n| u16::try_from(n).ok()) {
            Some(n) if n >= 1 => n,
            _ => return Err(invalid("group port must be an integer 1..=65535")),
        },
    };
    let users = match o.get("users") {
        None | Some(Value::Null) => Vec::new(),
        Some(u) => parse_users(u)?,
    };
    let extra_servers = match o.get("extra_servers") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => parse_string_list(v, "extra_servers")?,
    };
    let inactive_specifications = match o.get("inactive_specifications") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => parse_string_list(v, "inactive_specifications")?,
    };
    let probe_mode = match o.get("probe_mode") {
        None | Some(Value::Null) => "tcp".to_string(),
        Some(Value::String(s)) => crate::console::normalize_probe_mode(s)
            .ok_or_else(|| "probe_mode must be auto, tcp, http or websocket".to_string())?,
        Some(_) => return Err(invalid("probe_mode must be a string")),
    };
    let probe_interval_secs = match o.get("probe_interval_secs").or_else(|| o.get("poll_interval_secs")) {
        None | Some(Value::Null) => 0u32,
        Some(v) => match v.as_u64() {
            Some(0) => 0,
            Some(n) if (5..=3600).contains(&n) => n as u32,
            _ => return Err(invalid("probe_interval_secs must be 0 (disabled) or 5..=3600")),
        },
    };
    let group = Group {
        id, name, address, port, users, extra_servers, inactive_specifications, probe_mode, probe_interval_secs,
    };
    validate_group(&group)?;
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_groups() {
        let g = parse_group(&json!({"name": "Studio A", "address": "10.0.0.20", "port": 8084}), 1).unwrap();
        assert_eq!(g.id, 1);
        assert_eq!(g.name, "Studio A");
        assert_eq!(g.port, 8084);
        assert!(g.users.is_empty());
        let j = g.to_json();
        assert_eq!(j["address"], "10.0.0.20");
        assert_eq!(j["port"], 8084);
        assert_eq!(j["users"], json!([]));

        // port defaults to 8084; users accept objects and plain strings
        let g = parse_group(&json!({
            "name": "Gallery",
            "address": "gallery.local",
            "users": [
                {"name": "alice", "role": "Administrator"},
                {"name": "bob"},
                "carol"
            ]
        }), 2).unwrap();
        assert_eq!(g.port, 8084);
        assert_eq!(g.users.len(), 3);
        assert_eq!(g.users[0].role, "Administrator");
        assert_eq!(g.users[1].role, "Operator");
        assert_eq!(g.users[2].role, "Operator");
        assert_eq!(g.to_json()["users"][0]["role"], "Administrator");

        for bad in [
            json!([]),
            json!({"address": "a", "port": 1}),
            json!({"name": "", "address": "a"}),
            json!({"name": "g", "address": ""}),
            json!({"name": "g", "address": "a b"}),
            json!({"name": "g"}),
            json!({"name": 5, "address": "a"}),
            json!({"name": "g", "address": "a", "port": 0}),
            json!({"name": "g", "address": "a", "port": 65536}),
            json!({"name": "g", "address": "a", "port": "8084"}),
            json!({"name": "g", "address": "a", "port": -1}),
            json!({"name": "g", "address": "a", "users": "alice"}),
            json!({"name": "g", "address": "a", "users": [{"name": "alice", "role": "Root"}]}),
            json!({"name": "g", "address": "a", "users": [{"name": "", "role": "Operator"}]}),
            json!({"name": "g", "address": "a", "users": [{"name": "a"}, {"name": "a"}]}),
            json!({"name": "g", "address": "a", "users": [5]}),
            json!({"name": "g", "address": "a", "users": [{"role": "Operator"}]}),
            json!({"name": "g", "address": "a", "extra_servers": "srv1"}),
            json!({"name": "g", "address": "a", "extra_servers": [""]}),
            json!({"name": "g", "address": "a", "extra_servers": ["s1", "s1"]}),
            json!({"name": "g", "address": "a", "inactive_specifications": [5]}),
        ] {
            assert!(parse_group(&bad, 1).is_err(), "{bad} must be rejected");
        }
    }

    #[test]
    fn group_user_crud_and_extra_lists() {
        let mut g = parse_group(&json!({
            "name": "Studio B", "address": "10.0.0.30",
            "extra_servers": [" srv-extra-1 ", "srv-extra-2"],
            "inactive_specifications": ["legacy-encoder"]
        }), 7).unwrap();
        assert_eq!(g.extra_servers, vec!["srv-extra-1", "srv-extra-2"]);
        assert_eq!(g.inactive_specifications, vec!["legacy-encoder"]);
        let j = g.to_json();
        assert_eq!(j["extra_servers"][0], "srv-extra-1");
        assert_eq!(j["inactive_specifications"][0], "legacy-encoder");

        let u = g.add_user(&json!({"name": "alice", "role": "Administrator"})).unwrap();
        assert_eq!((u.name.as_str(), u.role.as_str()), ("alice", "Administrator"));
        let u = g.add_user(&json!({"name": "bob"})).unwrap();
        assert_eq!(u.role, "Operator");
        assert!(g.add_user(&json!({"name": "alice"})).is_err(), "duplicate user");
        assert!(g.add_user(&json!({"name": "eve", "role": "Root"})).is_err());
        assert!(g.add_user(&json!({"name": ""})).is_err());
        assert!(g.add_user(&json!([])).is_err());

        let u = g.update_user("bob", &json!({"role": "Scheduler"})).unwrap();
        assert_eq!(u.role, "Scheduler");
        let u = g.update_user("bob", &json!({"name": "robert"})).unwrap();
        assert_eq!(u.name, "robert");
        assert_eq!(u.role, "Scheduler");
        assert!(g.update_user("robert", &json!({"role": "Nope"})).is_err());
        assert!(g.update_user("robert", &json!({"name": "alice"})).is_err());
        assert!(g.update_user("robert", &json!({})).is_err());
        assert!(g.update_user("robert", &json!({"other": 1})).is_err());
        assert!(g.update_user("missing", &json!({"role": "Monitor"})).is_err());
        assert_eq!(g.users.len(), 2);
        let removed = g.remove_user("alice").unwrap();
        assert_eq!(removed.name, "alice");
        assert!(g.remove_user("alice").is_err());
        assert_eq!(g.users.len(), 1);
        assert_eq!(g.users[0].name, "robert");
    }
}

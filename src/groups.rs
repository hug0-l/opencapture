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
        })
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
    let group = Group { id, name, address, port, users };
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
        ] {
            assert!(parse_group(&bad, 1).is_err(), "{bad} must be rejected");
        }
    }
}

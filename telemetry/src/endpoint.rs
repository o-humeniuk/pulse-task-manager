//! A selected socket is evidence for a single action, never permission to stop future owners.
use super::*;
use std::{thread, time::Duration};

impl Port {
    pub fn endpoint(&self) -> String {
        if self.address.contains(':') {
            format!("[{}]:{}", self.address, self.number)
        } else {
            format!("{}:{}", self.address, self.number)
        }
    }
    pub fn serving(&self) -> bool {
        matches!(
            (self.protocol.as_str(), self.state.as_str()),
            ("TCP", "Listen") | ("UDP", "Bound")
        )
    }
    pub fn scope(&self) -> &'static str {
        if let Ok(ip) = self.address.parse::<std::net::IpAddr>() {
            if ip.is_unspecified() {
                return "All interfaces";
            }
            if ip.is_loopback() {
                return "Localhost";
            }
        }
        "Interface address"
    }
}
fn owns(list: &[Port], selected: &Port, key: Key) -> bool {
    selected.serving()
        && key.pid == selected.pid
        && key.birth != 0
        && list.iter().any(|v| v == selected)
}
#[derive(Clone, Copy, PartialEq)]
pub enum Stop {
    Close,
    End,
}

pub fn stop_owner(target: &Port, key: Key, how: Stop) -> Result<String, String> {
    let _verified = actions::checked(key, 0)?;
    let (before, ok) = ports();
    if !ok || !owns(&before, target, key) {
        return Err(
            "Ownership changed or could not be verified. No application was stopped.".into(),
        );
    }
    match how {
        Stop::Close => locks::request_close(key)?,
        Stop::End => apply(&[key], Action::End)?,
    }
    for _ in 0..10 {
        thread::sleep(Duration::from_millis(200));
        let (current, ok) = ports();
        if !ok {
            continue;
        }
        if !owns(&current, target, key) {
            let other = current
                .iter()
                .any(|v| v.serving() && v.protocol == target.protocol && v.number == target.number);
            return Ok(if other {
                format!(
                    "{} released this endpoint. Another binding remains on port {}.",
                    key.pid, target.number
                )
            } else {
                format!(
                    "No {} listener or binding remains on port {}.",
                    target.protocol, target.number
                )
            });
        }
    }
    Err("Release not confirmed. Check for save prompts or a restarted service.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn listener() -> Port {
        Port {
            address: "::1".into(),
            number: 3000,
            pid: 70,
            protocol: "TCP".into(),
            state: "Listen".into(),
            ..Default::default()
        }
    }
    #[test]
    fn no_pid_only_matches() {
        let k = Key { pid: 70, birth: 5 };
        let original = listener();
        assert!(owns(std::slice::from_ref(&original), &original, k));
        for wrong in [
            Port {
                pid: 71,
                ..listener()
            },
            Port {
                number: 3001,
                ..listener()
            },
            Port {
                address: "::".into(),
                ..listener()
            },
            Port {
                state: "Established".into(),
                ..listener()
            },
            Port {
                protocol: "UDP".into(),
                ..listener()
            },
        ] {
            assert!(!owns(&[wrong], &original, k))
        }
        assert!(!owns(&[listener()], &original, Key { birth: 0, ..k }));
    }
    #[test]
    fn dont_stop_clients() {
        let client = Port {
            state: "Established".into(),
            ..listener()
        };
        assert!(!client.serving());
        assert_eq!(client.endpoint(), "[::1]:3000");
        assert_eq!(client.scope(), "Localhost");
        assert!(
            Port {
                state: "Bound".into(),
                protocol: "UDP".into(),
                ..listener()
            }
            .serving()
        )
    }
}

use super::*;
#[derive(Default, Clone)]
pub struct Details {
    pub allowed: bool,
    pub threads: Vec<String>,
    pub modules: Vec<String>,
    pub affinity: usize,
    pub system_mask: usize,
    pub priority: String,
}
pub fn inspect(key: Key) -> Details {
    unsafe {
        let mut d = Details::default();
        let Some(h) = Handle::open(key.pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
            return d;
        };
        if h.times().map(|x| x.0) != Some(key.birth) {
            return d;
        }
        d.allowed = checked(key, 0).is_ok();
        d.priority = match GetPriorityClass(h.0) {
            NORMAL_PRIORITY_CLASS => "Normal",
            BELOW_NORMAL_PRIORITY_CLASS => "Below normal",
            ABOVE_NORMAL_PRIORITY_CLASS => "Above normal",
            IDLE_PRIORITY_CLASS => "Idle",
            HIGH_PRIORITY_CLASS => "High",
            REALTIME_PRIORITY_CLASS => "Realtime",
            _ => "Not available",
        }
        .into();
        GetProcessAffinityMask(h.0, &mut d.affinity, &mut d.system_mask);
        if let Some(s) = Handle::take(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)) {
            let mut t = THREADENTRY32 {
                dwSize: size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut ok = Thread32First(s.0, &mut t);
            while ok != 0 {
                if t.th32OwnerProcessID == key.pid {
                    d.threads.push(format!(
                        "TID {}     Base priority {}",
                        t.th32ThreadID, t.tpBasePri
                    ));
                }
                ok = Thread32Next(s.0, &mut t);
            }
        }
        if let Some(s) = Handle::take(CreateToolhelp32Snapshot(
            TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32,
            key.pid,
        )) {
            let mut t = MODULEENTRY32W {
                dwSize: size_of::<MODULEENTRY32W>() as u32,
                ..Default::default()
            };
            let mut ok = Module32FirstW(s.0, &mut t);
            while ok != 0 {
                d.modules.push(string(&t.szModule));
                ok = Module32NextW(s.0, &mut t);
            }
        }
        d
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    End,
    Priority(u32),
    Affinity(usize),
    Efficiency(bool),
}
pub(super) fn checked(key: Key, rights: u32) -> Result<Handle, String> {
    unsafe {
        let pid = key.pid;
        let mut session = 0;
        let mut ours = 0;
        if pid <= 4
            || pid == GetCurrentProcessId()
            || key.birth == 0
            || ProcessIdToSessionId(pid, &mut session) == 0
            || ProcessIdToSessionId(GetCurrentProcessId(), &mut ours) == 0
            || session == 0
            || session != ours
        {
            return Err("Protected process or different session".into());
        }
        let h =
            Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION | rights).ok_or("Access denied")?;
        if h.times().map(|x| x.0) != Some(key.birth) {
            return Err("Process identity changed".into());
        }
        let mut critical = 1;
        if IsProcessCritical(h.0, &mut critical) == 0 || critical != 0 {
            return Err("Critical or protected process".into());
        }
        Ok(h)
    }
}
pub fn apply(keys: &[Key], a: Action) -> Result<(), String> {
    if keys.is_empty() {
        return Err("No process selected".into());
    }
    let rights = if a == Action::End {
        PROCESS_TERMINATE
    } else {
        PROCESS_SET_INFORMATION
    };
    // Hold each verified handle until the whole operation finishes to avoid PID reuse.
    let targets = keys
        .iter()
        .map(|k| checked(*k, rights))
        .collect::<Result<Vec<_>, _>>()?;
    for h in targets.into_iter().rev() {
        unsafe {
            let ok = match a {
                Action::End => {
                    let mut critical = 1;
                    if IsProcessCritical(h.0, &mut critical) == 0 || critical != 0 {
                        return Err("Critical process check failed".into());
                    }
                    TerminateProcess(h.0, 1)
                }
                Action::Priority(p)
                    if matches!(
                        p,
                        NORMAL_PRIORITY_CLASS
                            | BELOW_NORMAL_PRIORITY_CLASS
                            | ABOVE_NORMAL_PRIORITY_CLASS
                            | IDLE_PRIORITY_CLASS
                    ) =>
                {
                    SetPriorityClass(h.0, p)
                }
                Action::Affinity(m) if m != 0 => SetProcessAffinityMask(h.0, m),
                Action::Efficiency(on) => {
                    let power = PROCESS_POWER_THROTTLING_STATE {
                        Version: 1,
                        ControlMask: 1,
                        StateMask: on as u32,
                    };
                    SetProcessInformation(
                        h.0,
                        ProcessPowerThrottling,
                        (&power as *const PROCESS_POWER_THROTTLING_STATE).cast(),
                        size_of_val(&power) as u32,
                    )
                }
                _ => return Err("Unsupported setting".into()),
            };
            if ok == 0 {
                let error = std::io::Error::last_os_error();
                // Ending one process can make related ones exit on their own.
                let mut code = STILL_ACTIVE as u32;
                if a == Action::End
                    && GetExitCodeProcess(h.0, &mut code) != 0
                    && code != STILL_ACTIVE as u32
                {
                    continue;
                }
                return Err(error.to_string());
            }
        }
    }
    Ok(())
}
#[test]
fn refuses_reserved_ids() {
    assert!(checked(Key::default(), 0).is_err());
}

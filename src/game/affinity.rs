//! Linux affinity is per-thread. Set it before exec, before the JVM creates
//! workers, and check every restored thread before handing over game arguments.
use anyhow::{Context, Result, ensure};
use rustix::thread::{CpuSet, sched_getaffinity, sched_setaffinity};
use std::{fs, os::unix::process::CommandExt, process::Command};

fn index(value: &str) -> Result<usize> {
    ensure!(
        !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()),
        "请填写逻辑 CPU 编号，例如 2 或 0,2-3"
    );
    let n = value.parse::<usize>().context("CPU 编号过大")?;
    ensure!(n < CpuSet::MAX_CPU, "CPU 编号超出支持范围");
    Ok(n)
}

fn list(value: &str) -> Result<CpuSet> {
    let mut mask = CpuSet::new();
    for item in value.split(',').map(str::trim) {
        let (a, b) = item.split_once('-').unwrap_or((item, item));
        let (lo, hi) = (index(a)?, index(b)?);
        ensure!(lo <= hi, "CPU 范围的起点不能大于终点");
        for n in lo..=hi {
            mask.set(n);
        }
    }
    Ok(mask)
}

pub fn format_list(mask: CpuSet) -> String {
    let mut ranges = vec![];
    let mut n = 0;
    while n < CpuSet::MAX_CPU {
        if mask.is_set(n) {
            let first = n;
            while n + 1 < CpuSet::MAX_CPU && mask.is_set(n + 1) {
                n += 1;
            }
            ranges.push(if first == n {
                first.to_string()
            } else {
                format!("{first}-{n}")
            });
        }
        n += 1;
    }
    ranges.join(",")
}

pub fn available() -> Result<CpuSet> {
    sched_getaffinity(None).context("无法读取本进程可用的 CPU")
}
pub fn resolve(value: &str) -> Result<CpuSet> {
    let allowed = available()?;
    let mask = if let Some(id) = value.strip_prefix("core:") {
        let id = index(id)?;
        ensure!(
            allowed.is_set(id),
            "CPU {id} 不可用，可用编号为 {}",
            format_list(allowed)
        );
        let siblings = fs::read_to_string(format!(
            "/sys/devices/system/cpu/cpu{id}/topology/thread_siblings_list"
        ))
        .context("无法读取物理核心拓扑，请使用逻辑 CPU 编号")?;
        let mut mask = list(siblings.trim())?;
        ensure!(mask.is_set(id), "无法确认物理核心拓扑");
        for n in 0..CpuSet::MAX_CPU {
            if !allowed.is_set(n) {
                mask.unset(n);
            }
        }
        mask
    } else {
        list(value)?
    };
    for n in 0..CpuSet::MAX_CPU {
        ensure!(
            !mask.is_set(n) || allowed.is_set(n),
            "CPU {n} 不可用，可用编号为 {}",
            format_list(allowed)
        );
    }
    Ok(mask)
}

pub fn bind(cmd: &mut Command, mask: CpuSet) {
    // SAFETY: the child performs only affinity syscalls and stack operations.
    // No locks, allocations, filesystem access or formatting after fork.
    unsafe {
        cmd.pre_exec(move || {
            sched_setaffinity(None, &mask)?;
            if sched_getaffinity(None)? != mask {
                return Err(std::io::Error::from_raw_os_error(
                    rustix::io::Errno::INVAL.raw_os_error(),
                ));
            }
            Ok(())
        });
    }
}

pub fn verify(pid: u32, mask: CpuSet) -> Result<()> {
    let mut checked = 0;
    for entry in fs::read_dir(format!("/proc/{pid}/task"))? {
        let path = entry?.path().join("status");
        let text = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e)
                if matches!(e.kind(), std::io::ErrorKind::NotFound)
                    || e.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error()) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let value = text
            .lines()
            .find_map(|s| s.strip_prefix("Cpus_allowed_list:"))
            .context("无法检查 Java 线程 CPU 绑定")?;
        ensure!(
            list(value.trim())? == mask,
            "恢复后 Java 线程的 CPU 绑定不匹配"
        );
        checked += 1;
    }
    ensure!(checked > 0, "找不到 Java 线程");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_ranges_are_bounded_and_deduplicated() -> Result<()> {
        assert_eq!(format_list(list("5, 0,2-4,3,7")?), "0,2-5,7");
        for value in [
            "", ",", "-1", "0,", "2-1", "1-2-3", "abc", "10000000", "core:",
        ] {
            assert!(resolve(value).is_err(), "{value}");
        }
        let allowed = available()?;
        assert_eq!(resolve(&format_list(allowed))?, allowed);
        if let Some(cpu) = (0..CpuSet::MAX_CPU).find(|n| !allowed.is_set(*n)) {
            assert!(resolve(&cpu.to_string()).is_err());
        }
        Ok(())
    }
    #[test]
    fn every_java_thread_inherits_affinity_and_launcher_is_unchanged() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let source = dir.join("Bound.java");
        fs::write(
            &source,
            r#"class Bound {
            public static void main(String[] argv) throws Exception {
                for (int i=0;i<6;i++) {
                    Thread worker = new Thread(() -> java.util.concurrent.locks.LockSupport.park());
                    worker.setDaemon(true);
                    worker.start();
                }
                System.out.println("ready");
                System.in.read();
            }
        }"#,
        )?;
        let original = available()?;
        let id = (0..CpuSet::MAX_CPU)
            .rev()
            .find(|n| original.is_set(*n))
            .unwrap();
        let mut opts = super::super::options::Options::default();
        opts.set("cpu", &id.to_string())?;
        let mut cmd = opts.command(std::path::Path::new("java"), None)?;
        use std::{io::BufRead, process::Stdio};
        let mut child = cmd
            .arg(source)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let result = (|| -> Result<()> {
            let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            output.read_line(&mut line)?;
            ensure!(line.trim() == "ready", "JVM failed to start");
            let count = fs::read_dir(format!("/proc/{}/task", child.id()))?.count();
            ensure!(count >= 7, "missing workers");
            let mask = resolve(&id.to_string())?;
            verify(child.id(), mask)?;
            println!("verified {count} JVM threads on CPU {id}");
            ensure!(available()? == original, "launcher affinity changed");
            Ok(())
        })();
        drop(child.stdin.take());
        ensure!(child.wait()?.success(), "JVM did not exit normally");
        result
    }
}

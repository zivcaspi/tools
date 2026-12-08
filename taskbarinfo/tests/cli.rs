#![cfg(target_os = "windows")]

use std::{
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

fn invoke(args: &[&str]) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_taskbarinfo"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start command mode");
    let deadline = Instant::now() + Duration::from_secs(10);
    while process.try_wait().expect("query command process").is_none() {
        if Instant::now() >= deadline {
            process.kill().expect("stop unresponsive command");
            process.wait().expect("wait for stopped command");
            panic!("command {args:?} did not exit");
        }
        sleep(Duration::from_millis(10));
    }
    process.wait_with_output().expect("read command output")
}

#[test]
fn help_prints_usage_to_redirected_stdout_and_exits() {
    let output = invoke(&["-help"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).expect("UTF-8 usage");
    assert!(text.contains("Usage: taskbarinfo.exe [-install] [-name NAME]"));
    assert!(text.contains("current user"));
}

#[test]
fn invalid_arguments_print_usage_to_stderr_and_exit_with_error() {
    for args in [
        vec!["-unknown"],
        vec!["-help", "extra"],
        vec!["-name"],
        vec!["-name", ""],
        vec!["-name", "one", "two"],
        vec!["-name", "one", "-name", "two"],
    ] {
        let output = invoke(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let text = String::from_utf8(output.stderr).expect("UTF-8 error");
        assert!(text.contains("Usage: taskbarinfo.exe"));
    }
}

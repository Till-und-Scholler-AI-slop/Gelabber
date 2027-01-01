//! A private D-Bus session bus for one test.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// Ends the bus with the test, also one that failed.
pub struct Daemon(std::process::Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A session bus of its own without service files, or none where
/// dbus-daemon is not installed: the test then calls
/// [`crate::missing`]. Any other failure fails the test.
pub fn private_bus(name: &str) -> Option<(Daemon, String)> {
    const CONFIG: &str = r#"<busconfig>
      <type>session</type>
      <listen>unix:tmpdir=/tmp</listen>
      <auth>EXTERNAL</auth>
      <policy context="default">
        <allow send_destination="*" eavesdrop="true"/>
        <allow eavesdrop="true"/>
        <allow own="*"/>
      </policy>
    </busconfig>"#;
    let config =
        std::env::temp_dir().join(format!("gelabber-bus-{}-{name}.conf", std::process::id()));
    std::fs::write(&config, CONFIG).expect("the bus configuration");
    let spawned = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn();
    let mut daemon = match spawned {
        Ok(daemon) => daemon,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => panic!("dbus-daemon: {error}"),
    };
    let output = daemon.stdout.take().expect("piped");
    let daemon = Daemon(daemon);
    let mut address = String::new();
    BufReader::new(output)
        .read_line(&mut address)
        .expect("the bus address");
    assert!(
        !address.trim().is_empty(),
        "dbus-daemon printed no address (it exited, or rejected {})",
        config.display()
    );
    let _ = std::fs::remove_file(config);
    Some((daemon, address.trim().to_owned()))
}

//! The terminal version must keep printing exactly what it printed before
//! the brain loop was shared with the 3D version.

fn run(args: &[&str]) -> String {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_rustyworm")).args(args).output().unwrap();
    assert!(o.status.success());
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn default_room_unchanged() {
    assert_eq!(run(&["--headless", "90"]), include_str!("golden/default_90s.txt"));
}

#[test]
fn random_room_unchanged() {
    assert_eq!(run(&["--headless", "90", "--random-room", "--seed", "7"]), include_str!("golden/random7_90s.txt"));
}

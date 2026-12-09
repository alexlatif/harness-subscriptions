use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_harness-subscriptions"))
        .arg("--profile")
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn creates_a_private_profile_and_preserves_it_on_repeat_init() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("profile");
    let first = run(&dir, &["init"]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    for name in ["config.yaml", "client.key", "identity.pem", "cert.pem"] {
        assert_eq!(
            fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let before = fs::read(dir.join("client.key")).unwrap();
    assert!(!run(&dir, &["init"]).status.success());
    assert_eq!(fs::read(dir.join("client.key")).unwrap(), before);
}
#[test]
fn attachment_rejects_a_public_listener_before_creating_a_profile() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("upstream.yaml");
    fs::write(
        &config,
        "host: 0.0.0.0\nport: 8317\napi-keys: [local-test-marker]",
    )
    .unwrap();
    let dir = temp.path().join("profile");
    let reply = run(
        &dir,
        &[
            "init",
            "--attach",
            config.to_str().unwrap(),
            "--model",
            "test-model",
        ],
    );
    assert!(!reply.status.success() && !dir.exists());
    assert!(!String::from_utf8_lossy(&reply.stderr).contains("local-test-marker"));
}
#[test]
fn attachment_exposes_one_named_route_and_keeps_oauth_separate() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("upstream.yaml");
    fs::write(&config,"host: 127.0.0.1\nport: 8317\napi-keys: [local-test-marker]\nauth-dir: /existing/account/store").unwrap();
    let dir = temp.path().join("profile");
    assert!(
        run(
            &dir,
            &[
                "init",
                "--attach",
                config.to_str().unwrap(),
                "--model",
                "test-model"
            ]
        )
        .status
        .success()
    );
    let generated: serde_yaml::Value =
        serde_yaml::from_slice(&fs::read(dir.join("config.yaml")).unwrap()).unwrap();
    assert_eq!(
        generated["openai-compatibility"][0]["base-url"].as_str(),
        Some("http://127.0.0.1:8317/v1")
    );
    assert_eq!(
        generated["openai-compatibility"][0]["models"][0]["name"].as_str(),
        Some("test-model")
    );
    assert_eq!(generated["auth-dir"].as_str(), dir.join("auth").to_str());
    assert!(!run(&dir, &["login", "codex"]).status.success());
}

#[test]
fn cloud_modes_refuse_the_launcher_before_catalog_discovery() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("profile");
    assert!(run(&dir, &["init"]).status.success());
    for (name, value) in [
        ("HARNESS_MANAGED_INFERENCE", "1"),
        ("HARNESS_NODE_TIER", "small"),
    ] {
        let reply = Command::new(env!("CARGO_BIN_EXE_harness-subscriptions"))
            .arg("--profile")
            .arg(&dir)
            .args([
                "run",
                "--model",
                "test",
                "--input-rate",
                "1",
                "--output-rate",
                "1",
                "--",
                "true",
            ])
            .env_remove("HARNESS_MANAGED_INFERENCE")
            .env_remove("HARNESS_NODE_TIER")
            .env(name, value)
            .output()
            .unwrap();
        assert!(!reply.status.success());
        assert!(String::from_utf8_lossy(&reply.stderr).contains("self-hosted"));
    }
}

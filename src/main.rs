//! Local profile and process launcher. CLIProxyAPI owns OAuth and inference.
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use rand::{RngCore, rngs::OsRng};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Parser)]
#[command(version, about = "Connect local Harness to CLIProxyAPI")]
struct Cli {
    /// Private profile directory. Defaults to ~/.config/harness-subscriptions.
    #[arg(long, env = "HARNESS_SUBSCRIPTIONS_PROFILE", global = true)]
    profile: Option<PathBuf>,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Generate a private TLS identity and a CLIProxyAPI profile.
    Init {
        #[arg(long, default_value_t = 18417)]
        port: u16,
        /// Attach to an existing loopback HTTP CLIProxyAPI, using its local client key.
        #[arg(long, requires = "model")]
        attach: Option<PathBuf>,
        /// Exact catalog ID to expose when attaching.
        #[arg(long, requires = "attach")]
        model: Option<String>,
    },
    /// Run a provider login through CLIProxyAPI.
    Login {
        #[arg(value_enum, default_value_t = LoginProvider::Codex)]
        provider: LoginProvider,
    },
    /// Run the profile's CLIProxyAPI in the foreground.
    Serve,
    /// Print model IDs advertised by this profile.
    Models,
    /// Run a compatible Harness process with this profile as its sole provider.
    Run {
        #[arg(long)]
        model: String,
        /// Input budget weight in microdollars per million tokens.
        #[arg(long, env = "HARNESS_MODEL_INPUT_RATE")]
        input_rate: u64,
        /// Output budget weight in microdollars per million tokens.
        #[arg(long, env = "HARNESS_MODEL_OUTPUT_RATE")]
        output_rate: u64,
        /// Program and arguments, such as: -- /path/to/harness serve --state ./state
        #[arg(trailing_var_arg = true, required = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum LoginProvider {
    Codex,
    Claude,
    Kimi,
    Antigravity,
    Xai,
    Devin,
}
impl LoginProvider {
    fn flag(self) -> &'static str {
        match self {
            Self::Codex => "-codex-device-login",
            Self::Claude => "-claude-login",
            Self::Kimi => "-kimi-login",
            Self::Antigravity => "-antigravity-login",
            Self::Xai => "-xai-login",
            Self::Devin => "-devin-login",
        }
    }
}

#[derive(Deserialize)]
struct Existing {
    host: String,
    port: u16,
    #[serde(rename = "api-keys")]
    keys: Vec<String>,
    tls: Option<Tls>,
}
#[derive(Deserialize)]
struct Tls {
    #[serde(default)]
    enable: bool,
}

fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)?;
    Ok(())
}
fn private_dir(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}
fn attach_route(path: &Path, model: &str, port: u16) -> Result<serde_json::Value> {
    // Parse only the local service settings. Never enumerate the OAuth directory.
    let file = fs::File::open(path).context("Open existing CLIProxyAPI configuration")?;
    ensure!(
        file.metadata()?.len() <= 1024 * 1024,
        "Existing config exceeds 1 MiB"
    );
    let c: Existing = serde_yaml::from_reader(file)
        .map_err(|_| anyhow::anyhow!("Invalid existing CLIProxyAPI configuration"))?;
    ensure!(
        c.host == "127.0.0.1" && c.port > 0 && c.port != port && !c.tls.is_some_and(|t| t.enable),
        "Attach requires a separate plain HTTP CLIProxyAPI on 127.0.0.1"
    );
    let key = c
        .keys
        .first()
        .filter(|k| !k.trim().is_empty())
        .context("Existing proxy has no local client key")?;
    ensure!(
        !model.trim().is_empty() && !model.contains(['\r', '\n']),
        "Invalid model ID"
    );
    Ok(
        json!([{"name":"local-subscription","base-url":format!("http://127.0.0.1:{}/v1",c.port),
        "api-key-entries":[{"api-key":key}],"models":[{"name":model,"alias":model}]}]),
    )
}

fn init(dir: &Path, port: u16, attach: Option<&Path>, model: Option<&str>) -> Result<()> {
    ensure!(port != 0, "Choose a fixed nonzero port");
    let route = attach
        .map(|p| attach_route(p, model.unwrap_or_default(), port))
        .transpose()?;
    fs::create_dir_all(dir.parent().context("Profile needs a parent directory")?)?;
    private_dir(dir).context("Create a new profile (the destination must be unused)")?;
    let result = (|| -> Result<()> {
        let auth = dir.join("auth");
        private_dir(&auth)?;
        let cert = dir.join("cert.pem");
        let identity = dir.join("identity.pem");
        let status = Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-sha256",
                "-nodes",
                "-days",
                "365",
                "-subj",
                "/CN=Harness Local Subscription",
                "-addext",
                "subjectAltName=IP:127.0.0.1",
                "-addext",
                "basicConstraints=critical,CA:FALSE",
                "-addext",
                "extendedKeyUsage=serverAuth",
                "-keyout",
            ])
            .arg(&identity)
            .arg("-out")
            .arg(&cert)
            .stderr(Stdio::null())
            .status()
            .context("Run OpenSSL with support for req -addext")?;
        ensure!(
            status.success(),
            "OpenSSL could not create the profile identity (OpenSSL 3 recommended)"
        );
        for p in [&cert, &identity] {
            fs::set_permissions(p, fs::Permissions::from_mode(0o600))?;
        }
        let mut random = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut random)
            .context("Generate local client key")?;
        let key: String = random.iter().map(|b| format!("{b:02x}")).collect();
        save(&dir.join("client.key"), key.as_bytes())?;
        let mut config = json!({"host":"127.0.0.1","port":port,"tls":{"enable":true,"cert":cert,"key":identity},
            "auth-dir":auth,"api-keys":[key],"request-retry":0,"logging-to-file":false,
            "remote-management":{"allow-remote":false,"disable-control-panel":true}});
        if let Some(routes) = route {
            config["openai-compatibility"] = routes;
            save(
                &dir.join("attached-model"),
                model.unwrap_or_default().as_bytes(),
            )?;
        }
        save(&dir.join("port"), port.to_string().as_bytes())?;
        save(
            &dir.join("config.yaml"),
            serde_yaml::to_string(&config)?.as_bytes(),
        )?;
        Ok(())
    })();
    if result.is_err() {
        fs::remove_dir_all(dir).context("Remove incomplete new profile")?;
    }
    result
}

fn proxy(dir: &Path) -> Command {
    let mut cmd = Command::new("cliproxyapi");
    // CLIProxyAPI can load .env and optional remote credential stores at startup.
    // Start in the profile and pass only the OS settings needed for a local login.
    cmd.env_clear().current_dir(dir);
    for name in [
        "HOME",
        "PATH",
        "USER",
        "LANG",
        "LC_ALL",
        "TERM",
        "TMPDIR",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.arg("-config").arg(dir.join("config.yaml"));
    cmd
}
fn catalog(dir: &Path, port: u16) -> Result<Vec<String>> {
    // curl reads the bearer header on stdin, keeping it out of argv.
    let key = fs::read_to_string(dir.join("client.key"))?;
    let mut child = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--max-time",
            "15",
            "--noproxy",
            "*",
            "--cacert",
        ])
        .arg(dir.join("cert.pem"))
        .args(["--header", "@-"])
        .arg(format!("https://127.0.0.1:{port}/v1/models"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    writeln!(
        child.stdin.take().context("Open curl stdin")?,
        "Authorization: Bearer {}",
        key.trim()
    )?;
    let mut data = Vec::new();
    child
        .stdout
        .take()
        .context("Open curl stdout")?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(
        child.wait()?.success() && data.len() <= 1024 * 1024,
        "Model catalog unavailable"
    );
    #[derive(Deserialize)]
    struct Catalog {
        data: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }
    Ok(serde_json::from_slice::<Catalog>(&data)?
        .data
        .into_iter()
        .map(|m| m.id)
        .collect())
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    let path = match cli.profile {
        Some(p) => p,
        None => PathBuf::from(std::env::var_os("HOME").context("Set HOME or --profile")?)
            .join(".config/harness-subscriptions"),
    };
    let dir = std::path::absolute(path)?;
    if let Action::Init {
        port,
        attach,
        model,
    } = cli.action
    {
        return init(&dir, port, attach.as_deref(), model.as_deref());
    }
    let meta = fs::symlink_metadata(&dir).context("Initialize the profile first")?;
    ensure!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "Use a private profile directory (0700)"
    );
    let port: u16 = fs::read_to_string(dir.join("port"))?.trim().parse()?;
    let mut cmd = match cli.action {
        Action::Init { .. } => unreachable!(),
        Action::Login { provider } => {
            ensure!(
                !dir.join("attached-model").try_exists()?,
                "Attached profile uses the existing proxy login"
            );
            let mut cmd = proxy(&dir);
            if matches!(provider, LoginProvider::Codex) {
                cmd.arg("-no-browser");
            }
            cmd.arg(provider.flag());
            cmd
        }
        Action::Serve => proxy(&dir),
        Action::Models => {
            for id in catalog(&dir, port)? {
                println!("{id}");
            }
            return Ok(());
        }
        Action::Run {
            model,
            input_rate,
            output_rate,
            command,
        } => {
            ensure!(
                std::env::var("HARNESS_MANAGED_INFERENCE").as_deref() != Ok("1")
                    && std::env::var_os("HARNESS_NODE_TIER").is_none(),
                "Use a self-hosted Harness workspace"
            );
            ensure!(
                catalog(&dir, port)?.contains(&model),
                "The selected model is absent from the authenticated local catalog"
            );
            let mut cmd = Command::new(&command[0]);
            cmd.args(&command[1..])
                .env(
                    "HARNESS_MODEL_URL",
                    format!("https://127.0.0.1:{port}/v1/chat/completions"),
                )
                .env("HARNESS_MODEL_INPUT_RATE", input_rate.to_string())
                .env("HARNESS_MODEL_OUTPUT_RATE", output_rate.to_string())
                .env("HARNESS_MODEL", model)
                .env("HARNESS_MODEL_KEY_FILE", dir.join("client.key"))
                .env("HARNESS_LOCAL_MODEL_CERT_FILE", dir.join("cert.pem"))
                .env_remove("HARNESS_MODEL_KEY");
            for variable in [
                "HARNESS_FALLBACK_MODEL_URL",
                "HARNESS_FALLBACK_MODEL_KEY",
                "HARNESS_FALLBACK_MODEL",
            ] {
                cmd.env_remove(variable);
            }
            cmd
        }
    };
    let error = cmd.exec();
    bail!("Could not launch process: {error}");
}

# Harness Subscriptions

Run a self-hosted Harness workspace on a model subscription you already use. CLIProxyAPI signs you in and refreshes the session. Harness sends model requests to a private HTTPS port on the same machine.

```text
Harness ── pinned local HTTPS ── CLIProxyAPI ── provider
  │                                 │
  └─ Plans, checks, usage            └─ sign-in, refresh, model catalog
```

[Harness docs](https://harness.ragnarok.com/landing/docs/) · [CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI) · [MIT license](LICENSE)

## Install

The macOS arm64 bundle includes the compatible Harness server, web interface, Hound file tool, and subscription launcher. It runs on your Mac. Hosted Harness accounts continue to use their configured inference service. The binaries carry macOS ad-hoc signatures. Install Git, curl, OpenSSL 3 and CLIProxyAPI first. The tested CLIProxyAPI version is **7.3.0**.

```sh
brew install cliproxyapi openssl@3
mkdir -p ~/code/harness-local
cd ~/code/harness-local
base=https://github.com/alexlatif/harness-subscriptions/releases/download/v0.1.0
curl -fLO "$base/harness-local-macos-arm64.tar.gz"
curl -fLO "$base/SHA256SUMS"
shasum -a 256 -c SHA256SUMS
tar -xzf harness-local-macos-arm64.tar.gz
cd harness-local
export PATH="$PWD/bin:$PATH"
```

If you build the launcher from source, use `cargo install --locked --path .` and supply a self-hosted Harness build that supports `HARNESS_LOCAL_MODEL_CERT_FILE`.

## Connect a subscription

### Attach an existing local proxy · tested on macOS

Keep your existing CLIProxyAPI running. Initialize a fresh companion profile and name one model from your existing catalog:

```sh
harness-subscriptions init --attach ~/.cli-proxy-api/config.yaml --model <existing-model-id>
harness-subscriptions serve
```

Attachment supports an existing HTTP listener bound to `127.0.0.1`. The generated profile exposes your chosen model through a second, TLS-enabled CLIProxyAPI process. It stores the original listener’s first local client key. The original process retains its provider credentials and routing policy. Select a subscription-backed route if your proxy also offers metered API keys.

The Mac qualification used this path for chat, two coding Tasks, independent review and the combined project check. A new chat succeeded after restarting both processes. The test identified the local model route. Provider billing attribution depends on the upstream configuration.

### Sign in with a new profile

If you are starting without an existing proxy, CLIProxyAPI provides device sign-in:

```sh
harness-subscriptions init
harness-subscriptions login codex
harness-subscriptions serve
```

Complete the provider prompt shown in your terminal. Fresh device sign-in and token refresh remain unverified for this release. The launcher also delegates Claude, Kimi, Antigravity, xAI and Devin sign-ins where the installed CLIProxyAPI supports them.

## Start Harness

In another terminal, open the extracted bundle and use a model ID listed by your local profile. The example values weight input and output at $1 per million tokens for Harness budgeting. Set the weights you want your workspace to enforce. Provider quotas and billing follow the account you selected.

```sh
cd ~/code/harness-local/harness-local
export PATH="$PWD/bin:$PATH"
export HARNESS_HOUND="$PWD/bin/hound-stdio"
harness-subscriptions models
harness-subscriptions run --model <catalog-id> \
  --input-rate 1000000 --output-rate 1000000 -- \
  harness serve \
    --state ./subscription-state --web ./web --port 4177
```

Open the one-use link printed by Harness and ask a question in chat. The terminal equivalent, with the matching Harness binary, is:

```sh
harness work chat say \
  --state ./subscription-state --new 'What is 137 times 29?'
```

## Local operation

| Situation | What to do |
| --- | --- |
| A port is in use | Choose an unused companion port with `init --port 18427`. Pick a separate port for Harness. |
| Several profiles | Set `HARNESS_SUBSCRIPTIONS_PROFILE` to an absolute private directory in both terminals, or use `--profile` on each command. The default is `~/.config/harness-subscriptions`. |
| Certificate expired or client key rotated | Initialize a fresh profile. Attach it again or sign in, then restart both processes using the new profile. A generated identity lasts 365 days. |
| Catalog works but a request fails | Check the upstream subscription's availability and model entitlement. The catalog lists configured routes. Run a real chat request to verify inference. |
| Return to your previous provider | Stop both foreground processes and start Harness with your usual invocation and state. An attached upstream keeps its own lifecycle. |

The profile directory is private. It contains the TLS identity, client key, proxy configuration and any OAuth state created by CLIProxyAPI. Keep it outside Git. Harness disables redirects, ambient HTTP proxies and public certificate roots for this connection. The launcher removes the Harness fallback route and refuses managed-inference mode. The local listener still forwards model inputs to the selected provider.

## Explore the ecosystem

- **Harness** gives each coding Task its own checkout and records the checks on the combined result. [Developer docs](https://harness.ragnarok.com/landing/docs/)
- **OmniRoute** provides a self-hosted gateway with routing and fallback across providers. [Website](https://omniroute.online/) · [Source](https://github.com/cheaper-inference/OmniRoute)
- **Cheaper Inference** offers metered model access. Its **Prompt Studio** project lets you optimize prompts against examples and evaluation criteria. [Model marketplace](https://cheaperinference.com/) · [Prompt Studio source](https://github.com/cheaper-inference/prompt-studio)

This launcher is MIT licensed. CLIProxyAPI is a separately installed upstream dependency. Its providers determine which plans and clients their accounts support.

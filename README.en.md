# Agentandem

[한국어](README.md) | **English**

A local web board where you call Claude, GPT, Gemini, Grok and local LLMs from one screen, and let them ask and help each other. Runs on macOS and Windows, with its screen in English or Korean.

- **Tell main what to do**: Pick the agent that takes your requests (main). You can change it at any time.
- **Peers, not a hierarchy**: main only coordinates and reports back. Any agent can ask another agent, or disagree with it.
- **A full record**: Every message between agents is kept in the **Messages** tab on the right. The **Graph** tab shows the same conversation as a timeline: your requests run along the middle, and each agent that answers branches off from the request.
- **Pick up where you left off**: Click an earlier session to continue with the same project folder, agents, main and each agent's conversation.

![The Graph tab: a timeline of agents asking and answering each other](assets/graph-en.png)

## Install

### macOS

**1. Type it in the terminal yourself**

```bash
curl -fsSL https://raw.githubusercontent.com/Xterbase/Agentandem/main/install.sh | sh
```

**2. Ask an AI to do it** (paste this into Claude Code or a similar tool)

```text
Read install.sh at https://github.com/Xterbase/Agentandem and install agentandem on my Mac.
When it is done, check it with `agentandem --version` and tell me how to run it.
```

### Windows

**1. Type it in PowerShell yourself**

```powershell
irm https://raw.githubusercontent.com/Xterbase/Agentandem/main/install.ps1 | iex
```

**2. Ask an AI to do it** (paste this into Claude Code or a similar tool)

```text
Read install.ps1 at https://github.com/Xterbase/Agentandem and install agentandem on my Windows PC.
When it is done, check it with `agentandem --version` and tell me how to run it.
```

### Updating

When a new version is out, a notice appears below the header. Press **update** to install it and restart automatically. If work is in progress, you can press it once that work has finished. Running the install command above again also updates the app. In that case, quit agentandem and start it again to open the new version.

To see whether there is a new version, the app contacts this project's releases page on GitHub at startup and every 6 hours. Programs you build from source do not check.

## Getting started

```bash
agentandem show
```

1. Your browser opens. You can run the command from any folder. If you run it in a project folder, that folder is opened first.
2. Open the **gear** at the top right to see the state of each agent. Agents you have already installed and signed in to show `Connected`.
3. For the others, press **Connect**. It runs the official install command and opens the sign-in window.
4. Choose a project folder, the agents and main, then send your request.

To quit, press Ctrl-C in the terminal.

### Agents

| Name | Program it uses |
| --- | --- |
| Claude | [Claude Code](https://code.claude.com/docs) (`claude`) |
| GPT | [Codex CLI](https://github.com/openai/codex) (`codex`) |
| Gemini | [Antigravity CLI](https://antigravity.google/product/antigravity-cli) (`agy`) |
| Grok | [Grok CLI](https://x.ai/cli) (`grok`) |
| Local LLM | Codex CLI + [Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai) |

Gemini CLI (`gemini`) has not supported personal accounts since June 18, 2026, so Agentandem uses its successor, Antigravity CLI.

For local LLMs, models in a running Ollama or LM Studio are found automatically. If there are none, connecting downloads `gpt-oss:20b` (about 14 GB). We recommend models that support tool calls and have a context of 64K or more.

### Model and effort

Choose them next to each agent you turn on. They are remembered per session, and a change made mid-conversation applies from your next request. "Default" follows each CLI's own settings; for local LLMs it is the first model in the list. For Gemini, the effort is part of the model name.

### Language

The screen is in Korean when your browser is, and in English otherwise. You can also choose it under `Language · 언어` in the **gear**. Messages in the terminal follow the language of your computer, except that the Windows installer is in English only.

## Differences between systems

Agents work **without asking for confirmation**. So each one is allowed only as much as it can be kept from writing outside the project folder.

| | macOS | Windows |
| --- | --- | --- |
| Claude | Edit files, run commands | Edit files |
| GPT, local LLM | Edit files, run commands | As much as Codex's Windows sandbox allows |
| Gemini | Edit files, run commands | Edit files. Commands only on Windows 11 where the Antigravity sandbox is available |
| Grok | Edit files, run commands | Read only |

Claude and Grok do not support a write sandbox on Windows. For that reason, running commands is turned off for both, and Grok, which does not keep to the folder limit, can only read.

## Good to know

- Use it in folders you can restore with git.
- Even on macOS, the sandbox may allow writing to places such as temporary folders and the CLI's own settings folder.
- Reading is not limited to the project folder. Agents may also use the network.
- Project content is sent to the servers of the models the agents use. Only local LLMs process it on this computer. The message record is also passed to the agents working together.
- The web screen opens only on this computer, and needs a secret address that is created anew on every run. Do not share the address.

## How it works

- In one folder, agents work one at a time. Work in different folders can run at the same time.
- When an agent writes something like `TO grok: ...` in its answer, agentandem passes it to that peer and returns the reply.
- For each request of yours, agents can make up to 8 requests to each other, and one turn can take up to 30 minutes.
- Records are stored in `.agentandem/agentandem.db` in your home folder. If there are records under the former name, shareboard (`.shareboard`), they are copied on first start so you can continue. Each CLI stores its own conversations separately.

## Uninstall

- macOS: delete `~/.local/bin/agentandem`.
- Windows: delete the `%LOCALAPPDATA%\agentandem` folder.
- To delete the records too, delete `.agentandem` in your home folder. If `.shareboard` from the former name is there, delete it as well.

## Development

Supported operating systems:

- macOS: Apple Silicon (M1 or later). Intel Macs are not supported.
- Windows: 64-bit (x64)

Requires Rust 1.89 or later. The tests use fake agents, so they need no account and cost no usage.

```bash
cargo test
```

### Versions

- A complete overhaul raises the first number: v2
- An update that refines the screen or features raises the second: v1.1
- An update that only fixes errors raises the third: v1.0.1

`Cargo.toml` and the tags always have all three numbers: v1 is `1.0.0` and `v1.0.0`.

## License

[MIT](LICENSE). Agent logos come from [lobe-icons](https://github.com/lobehub/lobe-icons) (MIT); trademarks belong to their owners. The gear is from [Bootstrap Icons](https://github.com/twbs/icons) (MIT).

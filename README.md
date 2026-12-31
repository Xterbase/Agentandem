# Agentandem

**한국어** | [English](README.en.md)

Claude, GPT, Gemini, Grok과 로컬 LLM을 한 화면에서 부르고, 서로 묻고 돕게 하는 로컬 웹 보드입니다. macOS와 Windows에서 쓰고, 화면은 한국어와 영어로 나옵니다.

- **main에게 지시**: 지시를 받을 에이전트(main)를 고릅니다. 언제든 바꿀 수 있습니다.
- **동료 관계**: main은 조율하고 보고할 뿐입니다. 누구든 다른 에이전트에게 묻거나 반대할 수 있습니다.
- **기록**: 에이전트끼리 주고받은 메시지가 오른쪽 **Messages** 탭에 모두 남습니다. **Graph** 탭은 같은 대화를 시간선으로 보여 줍니다. 내 요청이 가운데 시간선이고, 답하는 에이전트마다 그 요청에서 갈라져 나갑니다.
- **이어가기**: 예전 세션을 누르면 프로젝트 폴더, 에이전트, main, 각 에이전트의 대화까지 그대로 이어집니다.

![Graph 탭: 에이전트끼리 묻고 답한 흐름을 보여 주는 시간선](assets/graph-ko.png)

## Install

### macOS

**1. 터미널에 직접 입력**

```bash
curl -fsSL https://raw.githubusercontent.com/Xterbase/Agentandem/main/install.sh | sh
```

**2. AI에게 시키기** (Claude Code 등에 붙여 넣으세요)

```text
https://github.com/Xterbase/Agentandem 의 install.sh를 읽고 내 Mac에 agentandem을 설치해 줘.
설치가 끝나면 `agentandem --version`으로 확인하고, 실행 방법을 알려 줘.
```

### Windows

**1. PowerShell에 직접 입력**

```powershell
irm https://raw.githubusercontent.com/Xterbase/Agentandem/main/install.ps1 | iex
```

**2. AI에게 시키기** (Claude Code 등에 붙여 넣으세요)

```text
https://github.com/Xterbase/Agentandem 의 install.ps1을 읽고 내 Windows에 agentandem을 설치해 줘.
설치가 끝나면 `agentandem --version`으로 확인하고, 실행 방법을 알려 줘.
```

### 업데이트

새 버전이 나오면 헤더 아래에 알림이 나옵니다. **update**를 누르면 새 버전을 설치하고 자동으로 다시 실행합니다. 진행 중인 작업이 있으면 끝난 뒤에 누를 수 있습니다. 위 설치 명령을 다시 실행해도 업데이트됩니다. 이때는 agentandem을 껐다가 켜야 새 버전이 열립니다.

새 버전이 있는지 보려고 켤 때와 6시간마다 GitHub의 릴리스 주소에 접속합니다. 소스에서 직접 빌드한 프로그램은 확인하지 않습니다.

## 시작하기

```bash
agentandem show
```

1. 브라우저가 열립니다. 어느 폴더에서 실행해도 되고, 프로젝트 폴더에서 실행하면 그 폴더가 먼저 열립니다.
2. 오른쪽 위 **톱니바퀴**에서 에이전트 상태를 봅니다. 이미 설치하고 로그인했다면 `연결됨`으로 나옵니다.
3. 아니라면 **연결**을 누릅니다. 공식 설치 명령을 실행하고 로그인 창까지 엽니다.
4. 프로젝트 폴더, 에이전트, main을 고르고 지시를 보냅니다.

끝낼 때는 터미널에서 Ctrl-C를 누릅니다.

### 에이전트

| 이름 | 쓰는 프로그램 |
| --- | --- |
| Claude | [Claude Code](https://code.claude.com/docs) (`claude`) |
| GPT | [Codex CLI](https://github.com/openai/codex) (`codex`) |
| Gemini | [Antigravity CLI](https://antigravity.google/product/antigravity-cli) (`agy`) |
| Grok | [Grok CLI](https://x.ai/cli) (`grok`) |
| 로컬 LLM | Codex CLI + [Ollama](https://ollama.com) 또는 [LM Studio](https://lmstudio.ai) |

Gemini CLI(`gemini`)는 2026년 6월 18일부터 개인 계정을 지원하지 않아 후속인 Antigravity CLI를 씁니다.

로컬 LLM은 켜져 있는 Ollama나 LM Studio의 모델을 자동으로 찾습니다. 모델이 하나도 없으면 연결할 때 `gpt-oss:20b`(약 14GB)를 받습니다. 도구 호출을 지원하고 컨텍스트가 64K 이상인 모델을 권합니다.

### 모델과 effort

켠 에이전트 옆에서 고릅니다. 세션마다 기억되고, 대화 도중에 바꿔도 다음 지시부터 적용됩니다. "기본"은 각 CLI의 설정을 따르고, 로컬 LLM에서는 목록의 첫 모델입니다. Gemini는 모델 이름에 effort가 들어 있습니다.

### 화면 언어

브라우저 언어가 한국어면 한국어로, 그 외에는 영어로 나옵니다. **톱니바퀴**의 `Language · 언어`에서 직접 고를 수도 있습니다. 터미널에 나오는 안내는 컴퓨터의 언어를 따르고, Windows 설치 안내는 영어로만 나옵니다.

## 운영체제별 차이

에이전트는 **확인을 묻지 않고** 일합니다. 그래서 프로젝트 폴더 밖에 쓰지 못하게 막을 수 있는 만큼만 허용합니다.

| | macOS | Windows |
| --- | --- | --- |
| Claude | 파일 수정, 명령 실행 | 파일 수정 |
| GPT, 로컬 LLM | 파일 수정, 명령 실행 | Codex의 Windows 샌드박스가 허용하는 만큼 |
| Gemini | 파일 수정, 명령 실행 | 파일 수정. 명령은 Antigravity 샌드박스를 쓸 수 있는 Windows 11에서만 |
| Grok | 파일 수정, 명령 실행 | 읽기만 |

Claude와 Grok은 Windows에서 쓰기 샌드박스를 지원하지 않습니다. 그래서 명령 실행을 끄고, 폴더 제한이 지켜지지 않는 Grok은 읽기만 하게 했습니다.

## 알아둘 점

- git으로 되돌릴 수 있는 폴더에서 쓰세요.
- macOS의 샌드박스도 임시 폴더와 CLI 자체 설정 폴더 등에는 쓰기를 허용할 수 있습니다.
- 읽기는 프로젝트 폴더로 제한되지 않습니다. 네트워크를 쓸 수도 있습니다.
- 프로젝트 내용은 각 에이전트가 쓰는 모델의 서버로 전송됩니다. 로컬 LLM만 이 컴퓨터 안에서 처리합니다. 메시지 기록도 함께 일하는 에이전트에게 전달됩니다.
- 웹 화면은 이 컴퓨터에서만 열리고, 실행할 때마다 새로 만드는 비밀 주소가 있어야 쓸 수 있습니다. 주소를 공유하지 마세요.

## 동작 방식

- 한 폴더에서는 에이전트가 한 번에 하나씩 일합니다. 다른 폴더의 작업은 동시에 돌릴 수 있습니다.
- 에이전트가 답에 `TO grok: ...`처럼 쓰면 agentandem이 그 동료에게 전달하고, 답을 돌려줍니다.
- 지시 하나에 에이전트끼리의 요청은 8번까지, 한 차례는 30분까지입니다.
- 기록은 홈 폴더의 `.agentandem/agentandem.db`에 저장됩니다. 예전 이름인 shareboard의 기록(`.shareboard`)이 있으면 처음 켤 때 복사해 와서 이어집니다. 각 CLI의 대화는 그 CLI가 따로 저장합니다.

## 삭제

- macOS: `~/.local/bin/agentandem`을 지웁니다.
- Windows: `%LOCALAPPDATA%\agentandem` 폴더를 지웁니다.
- 기록까지 지우려면 홈 폴더의 `.agentandem`을 지웁니다. 예전 이름의 `.shareboard`가 있으면 함께 지웁니다.

## 개발

지원 운영체제:

- macOS: Apple Silicon(M1 이상). Intel Mac은 지원하지 않습니다.
- Windows: 64비트(x64)

Rust 1.89 이상이 필요합니다. 테스트는 가짜 에이전트를 쓰므로 계정이나 사용량이 들지 않습니다.

```bash
cargo test
```

### 버전

- 큰 개편은 첫 자리를 올립니다: v2
- 화면이나 기능을 다듬은 업데이트는 둘째 자리를 올립니다: v1.1
- 오류만 고친 업데이트는 셋째 자리를 올립니다: v1.0.1

`Cargo.toml`과 태그에는 세 자리를 모두 씁니다. v1은 `1.0.0`과 `v1.0.0`입니다.

## 라이선스

[MIT](LICENSE). 에이전트 로고는 [lobe-icons](https://github.com/lobehub/lobe-icons)(MIT)에서 가져왔고, 상표권은 각 회사에 있습니다. 톱니바퀴는 [Bootstrap Icons](https://github.com/twbs/icons)(MIT)입니다.

# 이어서 작업하기

다른 컴퓨터나 새 세션에서 이어 갈 때 먼저 읽는 문서입니다. 2026-12-30 기준이며, 공개 전에 지웁니다.

## 정해진 것

- 이름은 Agentandem입니다(예전 이름 shareboard). 명령은 `agentandem`, 기록은 홈 폴더의 `.agentandem`입니다. 처음 켤 때 `.shareboard`의 기록을 복사하고, 원본은 그대로 둡니다.
- Pelta의 코드나 구조를 가져오지 않는 새 프로젝트입니다. macOS와 Windows를 동시에 개발합니다.
- `agentandem show`는 어느 폴더에서든 열립니다. 예전 세션을 누르면 폴더, 에이전트, main, 모델, effort, 대화가 이어집니다.
- 에이전트는 상하 관계가 아니라 동료이고, main은 바꿀 수 있습니다.
- 톱니바퀴는 연결 상태를 보고 버튼 하나로 설치와 로그인을 하는 곳입니다. 기본 모델이나 effort를 정하는 곳이 아닙니다.
- 목록은 Claude, GPT, Gemini, Grok, 맨 아래 로컬 LLM입니다.
- `</>` 버튼으로 에이전트 사이의 원문을 보는 기능은 나중 일입니다.

## 확인한 것 (macOS)

- 가짜 에이전트 테스트 17개, clippy, fmt 통과.
- 로컬 LLM을 보드에서 실제로 실행: 파일 만들기, 대화 이어가기, 폴더 밖 쓰기 차단.
- 톱니바퀴 화면, `install.sh`(로컬 파일로 대신해서 시험).

## 확인한 것 (Windows)

- GitHub의 Windows x64에서 빌드, clippy, 가짜 에이전트 테스트, 프로그램 시작 통과.
- 실제 PC에서 화면, 한글이 든 폴더, 실제 Claude의 응답과 파일 만들기, 이어서 지시하기, 정지 버튼.

## 확인하지 못한 것

- Windows에서 공백이 든 폴더, Claude가 아닌 실제 에이전트.
- 한 줄 설치: 릴리스와 같은 빌드를 GitHub의 깨끗한 Mac(Apple Silicon, Intel)과 Windows에 설치해 봅니다(`.github/install.sh`). 설치 파일을 바꾸는 PR과 릴리스할 때 실행되고, 통과해야 공개됩니다. 실제 GitHub 주소에서 받는 것은 공개한 뒤에만 볼 수 있습니다.
- `update` 버튼: 새 프로그램은 `install.sh`와 `install.ps1`이 설치합니다(프로그램 안에 들어 있습니다). 가짜 릴리스로만 시험했습니다(`.github/update.sh`). 비공개이거나 릴리스가 없으면 알림이 나오지 않습니다. 릴리스할 때는 `Cargo.toml`의 버전과 태그(`v0.2.0` 형식)를 같게 합니다.
- 실제 `.shareboard` 기록을 옮겨 오는 것(테스트로만 확인).
- 이 버전의 보드에서 Claude와 Grok 실제 실행. GPT와 Gemini는 로그인한 실행 자체를 못 해 봤습니다.
- `연결` 버튼의 실제 설치부터 로그인까지. LM Studio.
- Grok이 시작 직후 한 번 `로그인 필요`로 잘못 나왔습니다. 다시 확인한 네 번은 정상이었고 원인은 모릅니다.
- `qwen4:35b-a3b`는 다른 모델로 하던 대화를 이어받았을 때 도구 이름을 한 번 잘못 불렀습니다.

## Windows에서 할 일

1. Rust(MSVC)와 Visual Studio Build Tools의 C++ 도구를 준비합니다. SQLite를 함께 빌드하므로 C 컴파일러가 필요합니다.
2. `cargo clippy --locked --all-targets -- -D warnings`와 `cargo test --locked`를 통과시킵니다.
3. `cargo build --release` 후 `target\release\agentandem.exe show`로 화면, 톱니바퀴, 중지 버튼(자식 프로세스까지 끝나는지), 이미 열려 있을 때 다시 실행, 한글과 공백이 든 폴더를 확인합니다.
4. `install.ps1`은 릴리스가 없으므로 로컬 파일로 대신해서 시험합니다.
5. Codex의 Windows 샌드박스에서 GPT와 로컬 LLM이 실제로 파일을 고칠 수 있는지 봅니다. 읽기만 될 수 있다는 이슈가 있습니다.

Windows에서 Claude는 명령 실행 없이, Grok은 읽기만 하게 둔 것은 의도한 제한입니다. 폴더 밖 쓰기를 막을 방법이 없기 때문이니, 막히는지 확인하지 않고 풀지 마세요.

## 규칙

- 이름을 바꾸기 전에 받은 폴더에서는 한 번 `git remote set-url origin https://github.com/Xterbase/Agentandem.git`을 실행합니다.
- 한 번에 한 컴퓨터에서만 고칩니다. 시작할 때 `git pull`, 끝낼 때 커밋하고 푸시합니다.
- 커밋 이메일은 GitHub의 `noreply` 주소를 씁니다. 공개하면 커밋 기록도 보입니다.
- 공개 전환, 릴리스, 실제 에이전트 실행(사용량이 듭니다)은 사용자에게 먼저 묻습니다.

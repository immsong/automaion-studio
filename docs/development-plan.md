# Automation Studio v0.1.0 개발 계획

기준 문서: `docs/design.md`

- Milestone: `v0.1.0`
- 번호는 개발 순서이며 실제 GitHub Issue 번호와는 별개이다.
- 각 Issue는 기능 또는 모듈 단위로 작성하며, 제목과 구체적인 개발 범위만 정의한다.
- 세부 구현 방법과 검증은 개발 과정에서 진행한다. 설계서의 확정 범위를 변경하지 않는다.
- REST API는 인증 없이 동작하므로 신뢰할 수 있는 제한된 내부 네트워크에서 검증한다.
- 체크리스트, 진행률, 완료 조건 및 선행 작업은 별도로 관리하지 않는다.

## 개발 순서

| Phase | Issue 범위 | 개수 |
| --- | --- | ---: |
| Phase 1. Core 기본 기능 | 01~05 | 5 |
| Phase 2. Job 실행 엔진 | 06~14 | 9 |
| Phase 3. Trigger 및 실행 이력 | 15~19 | 5 |
| Phase 4. REST API | 20~24 | 5 |
| Phase 5. Flutter UI | 25~31 | 7 |
| Phase 6. 통합 검증 | 32~32 | 1 |

## GitHub Issue 일괄 등록

아래 GitHub Issue 작성용 섹션을 Issue Title/Body의 단일 원본으로 사용한다. 수동 등록도 가능하며, 자동 등록 시에는 `scripts/create-issues.sh`가 해당 섹션을 읽는다.

필수 도구: Bash, GitHub CLI (`gh`, 실제 등록 시). Ubuntu/macOS 또는 Windows Git Bash에서 실행한다.

```bash
# Preview only; no GitHub API requests.
bash scripts/create-issues.sh --dry-run

# Authenticate using GitHub CLI.
gh auth login

# Create issues in the explicitly selected repository.
bash scripts/create-issues.sh --repo OWNER/automation-studio --apply
```

- `--dry-run`은 로컬 문서만 읽어 생성 대상을 표시하며, GitHub의 기존 Issue를 조회하지 않는다.
- `--apply` 지정 시에만 실제 등록한다. `--repo`는 필수이다.
- 상단의 Milestone을 사용하며, 없으면 생성한다. 닫힌 Milestone은 사용하지 않고 오류로 중단한다.
- 기존 Open/Closed Issue의 제목과 완전히 일치하면 건너뛴다. 기존 Issue의 본문, 상태, Milestone은 변경하지 않는다.
- 등록 실패 시 중단하며, 원인을 해결한 후 같은 명령으로 재실행할 수 있다.
- 제목을 변경하면 새 Issue로 판단될 수 있으므로, 재등록 전 기존 Issue의 제목을 확인한다. 등록 스크립트를 동시에 여러 곳에서 실행하지 않는다.
- Issue를 추가할 때는 기존 `#### NN. Title`, `**Title**`, `text` 코드 블록, `**Body**`, `markdown` 코드 블록 형식을 유지한다. 번호는 01부터 연속하게 유지한다.

---

## GitHub Issue 작성용

<!-- issue-source -->

- Repository: `automation-studio`
- 아래의 Title과 Body를 각각 GitHub Issue의 제목과 본문에 복사하여 등록한다.
- 개발 순서 번호와 Phase는 문서 내 구분용이며, Issue 제목 및 본문에는 포함하지 않는다.
- 체크리스트, 진행률, 완료 조건 및 선행 작업 항목은 작성하지 않는다.

### Phase 1. Core 기본 기능

#### 01. Rust Core 프로젝트 초기화

**Title**

```text
Rust Core 프로젝트 초기화
```

**Body**

```markdown
- `core/`에 Rust 실행형 프로젝트를 생성하고 Windows x86_64 빌드 환경을 구성한다.
- Core EXE 위치를 기준으로 `data/`, `jobs/`, `history/`, `logs/` 경로를 관리하고 필요한 디렉터리를 생성한다.
- `config.toml` 로드 및 Bind 주소, Port 등 Core 환경 설정 관리 기능을 구성한다.
- 현재 작업 디렉터리(CWD)와 무관한 경로 처리 및 설정·디렉터리 접근 오류 처리를 구현한다.
- Core 중복 실행 방지와 명시적인 정상 종료를 위한 기본 실행 구조를 구성한다.
- 빌드 산출물 및 사용자 런타임 데이터가 Git에 포함되지 않도록 `.gitignore`를 구성한다.
```

---

#### 02. Windows 화면 캡처 구현

**Title**

```text
Windows 화면 캡처 구현
```

**Body**

```markdown
- Windows 데스크톱의 전체 화면을 캡처하는 기능을 구현한다.
- 다중 모니터 환경의 화면 배치, 해상도 및 가상 데스크톱 좌표 정보를 처리한다.
- 주 모니터 왼쪽 또는 위쪽에 위치한 모니터의 음수 좌표를 지원한다.
- DPI 배율을 고려하여 캡처 이미지의 픽셀 좌표와 실제 Windows 입력 좌표를 일관되게 관리한다.
- 캡처 결과를 이미지 검색에서 사용할 이미지 데이터와 PNG 형식으로 제공한다.
- 캡처 실패 및 유효하지 않은 화면 정보에 대한 오류를 처리한다.
```

---

#### 03. 이미지 검색 및 Best Match 구현

**Title**

```text
이미지 검색 및 Best Match 구현
```

**Body**

```markdown
- 전체 화면 캡처 데이터와 등록 PNG를 비교하는 Template Matching 기능을 구현한다.
- 사용자가 설정한 유사도 임계값을 적용하고 전체 화면에서 가장 높은 Score를 가진 후보를 선택한다.
- 동일한 최고 Score의 후보가 여러 개이면 좌측 상단부터 검색한 순서의 첫 번째 후보를 선택한다.
- 검출 성공 시 좌측 상단 화면 좌표, Width, Height, Score를 반환하고 미검출과 검색 오류를 구분한다.
- 검출 영역의 중심점과 사용자 지정 Offset을 실제 화면 좌표로 변환한다.
- 다중 모니터와 DPI 배율을 고려한 좌표 처리 기능과 연동하며 별도 검색 영역(ROI)은 사용하지 않는다.
```

---

#### 04. 마우스 제어 구현

**Title**

```text
마우스 제어 구현
```

**Body**

```markdown
- Windows 입력 제어 기능을 이용한 지정 화면 좌표로의 마우스 이동을 구현한다.
- 좌클릭, 우클릭 및 더블클릭 동작을 구현한다.
- 마우스 버튼 누름(Down)과 해제(Up), 드래그 동작을 구현한다.
- 마우스 휠 스크롤 동작을 구현한다.
- 화면 캡처와 공통 좌표 체계를 사용하여 다중 모니터, 음수 좌표 및 DPI 배율을 처리한다.
- 입력 제어 실패를 호출 측에 전달할 수 있도록 동작별 오류 처리를 구성한다.
```

---

#### 05. 키보드 제어 구현

**Title**

```text
키보드 제어 구현
```

**Body**

```markdown
- Windows 입력 제어 기능을 이용한 문자열 입력을 구현한다.
- Enter, Tab 등 단일 키 입력과 일반 키 입력을 처리한다.
- 키 누름(Down) 및 해제(Up) 동작을 독립적으로 제공한다.
- Ctrl, Shift, Alt 등 수정 키와 일반 키를 조합한 단축키 입력을 구현한다.
- 문자열 입력과 키 입력을 별개 동작으로 구분하고 입력 제어 오류를 호출 측에 전달한다.
```

### Phase 2. Job 실행 엔진

#### 06. Job / Step / Trigger 데이터 모델 정의

**Title**

```text
Job / Step / Trigger 데이터 모델 정의
```

**Body**

```markdown
- `schema_version`, Job ID, 표시 이름, 활성화 상태, Step 목록, Trigger 목록을 포함한 Job JSON 모델을 정의한다.
- 이미지 검색, 마우스 제어, 키보드 제어 및 Wait에 필요한 Step 종류와 파라미터를 정의한다.
- Manual, Interval, File Event, HTTP Trigger의 설정 모델을 정의한다.
- 필수 필드, 지원 종류, 파라미터 및 ID 형식 등 설정의 유효성 검증을 구현한다.
- Job Slug와 Step/Trigger UUID의 생성·유지·복제 정책을 모델에 반영한다.
- Step 배열의 순서를 실행 순서로 사용하고 재정렬 또는 수정 시 기존 ID가 유지되도록 한다.
```

---

#### 07. Job 저장 및 관리 구현

**Title**

```text
Job 저장 및 관리 구현
```

**Body**

```markdown
- `data/jobs/<job_id>/job.json`에서 기존 Job 정의를 로드하고 목록 및 상세 정보를 제공한다.
- Job 생성, 수정, 삭제 및 활성화·비활성화 처리 기능을 구현한다.
- Job ID와 디렉터리 이름의 일치 여부 및 ID 중복을 검증한다.
- Job ID는 생성 이후 유지하고 표시 이름만 변경할 수 있도록 처리한다.
- Job JSON과 이미지 참조의 유효성을 검증하고 설정 파일에 저장한다.
- Snapshot 생성과 동일 Job 설정의 수정·삭제를 동기화할 수 있는 기반을 구성한다.
- Job 변경 및 삭제 시 기존 대기 Run을 임의로 제거하지 않도록 한다.
```

---

#### 08. Job 이미지 리소스 관리 구현

**Title**

```text
Job 이미지 리소스 관리 구현
```

**Body**

```markdown
- 각 Job의 `images/` 디렉터리를 기준으로 PNG 이미지 등록, 목록 조회, 파일 조회 및 삭제를 구현한다.
- Job 정의에서는 `images/connect.png`와 같은 상대 경로를 사용한다.
- 등록 파일의 PNG 형식 및 이미지 로딩 가능 여부를 검증한다.
- 이미지 참조가 해당 Job의 `images/` 디렉터리 내부로 제한되도록 경로를 검증한다.
- 다른 Job의 이미지 변경 및 삭제가 현재 Job에 영향을 주지 않도록 리소스를 분리한다.
- Snapshot 생성과 이미지 등록·수정·삭제를 동기화하고 리소스 오류를 반환한다.
```

---

#### 09. SQLite Run 및 Step 기록 구현

**Title**

```text
SQLite Run 및 Step 기록 구현
```

**Body**

```markdown
- `data/history/history.db`를 초기화하고 `rusqlite`의 `bundled` feature를 이용한 SQLite 접근 구조를 구성한다.
- Run 기록과 Step 실행 기록을 저장하기 위한 DB 스키마를 정의한다.
- 실행 요청별 Run UUID와 FIFO 등록 순서를 위한 별도의 증가 정수 ID를 관리한다.
- Job ID, Trigger ID/종류, 상태, 요청·시작·종료 시간, 소요 시간 및 실패 원인을 기록한다.
- 실제 실행에 사용한 Job JSON을 Run 레코드에 보존할 수 있도록 구성한다.
- Step ID, Snapshot 기준 실행 순서, 시간, 결과 및 오류를 해당 Run에 연결하여 기록한다.
- 현재 Job이나 Trigger가 변경·삭제되더라도 기존 이력의 식별 정보와 결과를 유지한다.
```

---

#### 10. FIFO Queue 및 Run 상태 관리 구현

**Title**

```text
FIFO Queue 및 Run 상태 관리 구현
```

**Body**

```markdown
- 모든 실행 요청을 개별 Run으로 SQLite에 `queued` 상태로 등록하고 동일 Job의 중복 실행 요청도 모두 허용한다.
- 별도 영속 Queue 없이 SQLite의 `queued` Run을 실행 큐로 사용하며 큐 크기를 제한하지 않는다.
- DB 증가 정수 ID를 기준으로 가장 오래된 Run을 선택하고 `running` 전이 및 시작 시간 기록을 원자적으로 처리한다.
- 동시 실행 Run을 1개로 제한하고 실행 시작과 대기 취소 간의 충돌을 방지한다.
- `queued`, `running`, `success`, `failed`, `cancelled` 상태 전이와 종료 Run의 재등록 방지 정책을 구현한다.
- Core 시작 시 이전 `queued`/`running` Run을 `failed`로 변경하고 종료 시간과 재시작 실패 원인을 기록한다.
- 미완료 Run 정리 후 정상 실행을 시작하며 이전 Run은 자동 재실행하지 않는다.
```

---

#### 11. Job Snapshot 구현

**Title**

```text
Job Snapshot 구현
```

**Body**

```markdown
- Queue 등록 시 Job ID와 요청 메타데이터만 저장하고 실행 권한을 획득한 시점에 최신 Job 정의를 로드한다.
- Job 존재·활성화 여부, 정의의 유효성 및 실행에 필요한 PNG 이미지의 존재·로딩 가능 여부를 검증한다.
- Job JSON과 필요한 이미지 데이터를 일관된 메모리 Snapshot으로 구성한다.
- Snapshot 생성 중 동일 Job의 설정 및 이미지 변경·삭제를 동기화하고 생성 완료 후 잠금을 해제한다.
- 대기 중 변경된 Job은 최신 정의를 사용하며 삭제·비활성화 또는 이미지 누락 시 입력 동작 없이 `failed` 처리한다.
- 실행 중에는 설정 및 이미지의 수정·삭제와 무관하게 생성된 Snapshot만 사용한다.
- 첫 Step 실행 전에 실제 사용한 Job JSON을 DB에 기록하며 종료 시 메모리 Snapshot을 해제한다.
```

---

#### 12. Job Executor 구현

**Title**

```text
Job Executor 구현
```

**Body**

```markdown
- SQLite의 FIFO Queue에서 실행 권한을 획득한 Run을 처리하는 단일 Executor 실행 루프를 구성한다.
- Run별 Snapshot과 Execution Context를 생성하고 Step 목록 순서대로 실행할 수 있는 공통 호출 구조를 구현한다.
- 이미지 검색 결과 등 Run 내부 실행 데이터를 Context에서 관리하고 이전 Run의 상태를 재사용하지 않는다.
- Step 시작·종료 및 결과를 해당 Run의 Step ID와 실행 순서에 연결하여 기록한다.
- Step 실패 시 Abort하여 이후 Step을 실행하지 않고 실패한 Step 및 원인을 기록한다.
- 모든 Step 완료 시 `success`, 실패 또는 사용자 중지 시 해당 종료 상태를 기록한다.
- 현재 Run의 입력 정리, Snapshot 해제 및 결과 기록 완료 후 다음 Run을 실행한다.
```

---

#### 13. Step 동작 구현

**Title**

```text
Step 동작 구현
```

**Body**

```markdown
- Snapshot에 로드된 이미지를 이용한 Find Image Step과 유사도 임계값 및 Timeout 이내 재검색을 구현한다.
- 검색 결과를 현재 Run의 Execution Context에 저장하고 미검출 시간 초과 시 Step 실패로 처리한다.
- 지정 화면 좌표, 최근 이미지 검색 결과의 중심점 또는 Offset을 기준으로 마우스 이동·클릭 Step을 구현한다.
- 마우스 버튼 Down/Up, 드래그 및 스크롤 Step을 기존 입력 제어 기능과 연결한다.
- 문자열 입력, 단일 키, 키 Down/Up 및 조합키 Step을 기존 키보드 제어 기능과 연결한다.
- 설정된 시간만큼 대기하는 Wait Step을 구현한다.
- Step 설정 오류, 사용할 이미지 검색 결과 누락 및 입력 제어 실패를 Executor에 전달한다.
```

---

#### 14. Run 중지 및 입력 상태 정리 구현

**Title**

```text
Run 중지 및 입력 상태 정리 구현
```

**Body**

```markdown
- Run ID를 기준으로 실행 중인 Run의 개별 중지 요청을 처리한다.
- 실행 준비, 이미지 검색 및 Wait 수행 중에도 중지 요청을 확인하고 이후 Step 및 추가 입력을 중단한다.
- 대기 Run의 취소는 FIFO Queue 상태 관리 기능과 연동한다.
- 자동화가 누른 상태로 유지하는 키와 마우스 버튼을 Run별로 추적한다.
- 성공·실패·취소로 Run이 종료될 때 자동화가 제어한 입력만 가능한 범위에서 해제한다.
- 중지된 Run은 `cancelled`로 기록하고 입력 정리와 Snapshot 해제가 끝난 뒤 다음 Run을 실행한다.
```

### Phase 3. Trigger 및 실행 이력

#### 15. 공통 Trigger 실행 요청 구현

**Title**

```text
공통 Trigger 실행 요청 구현
```

**Body**

```markdown
- Manual, Interval, File Event, HTTP가 공통으로 사용할 실행 요청 진입점을 구현한다.
- 요청 대상 Job 및 해당 Trigger 설정의 활성화·유효성을 확인한다.
- 요청마다 고유 Run UUID를 생성하고 Job ID, 요청 당시 Trigger ID 및 종류, 요청 시간을 기록한다.
- 모든 요청을 동일한 SQLite FIFO Queue에 등록하고 DB 기록에 성공한 경우에만 접수 성공을 반환한다.
- 동일 Job에 대한 별개의 유효한 요청을 임의로 병합하거나 무시하지 않는다.
- 요청 접수 이후 Job 또는 Trigger가 변경되더라도 최초 실행 원인 정보는 유지한다.
```

---

#### 16. Interval Trigger 구현

**Title**

```text
Interval Trigger 구현
```

**Body**

```markdown
- Job에 등록된 Interval Trigger의 시간 간격을 읽어 주기적으로 실행 요청을 생성한다.
- 활성화된 Job 및 유효한 Trigger를 대상으로 Scheduler를 구성한다.
- Job/Trigger 등록, 수정, 삭제 및 활성화 상태 변경에 따라 주기 감시 정보를 갱신한다.
- 현재 Job의 실행 여부와 무관하게 주기 감시를 수행하고 발생한 실행 요청을 공통 Queue 등록 기능으로 전달한다.
- Core 종료 기간의 누락 실행은 소급하여 생성하지 않고 재시작 후 정상적인 주기 감시를 시작한다.
```

---

#### 17. File Event Trigger 구현

**Title**

```text
File Event Trigger 구현
```

**Body**

```markdown
- File Event Trigger에 설정된 파일 경로와 생성·변경·삭제 등 이벤트 종류를 기준으로 감시 기능을 구성한다.
- Job/Trigger 설정 및 활성화 상태 변경에 따라 감시 대상과 조건을 갱신한다.
- Windows 파일 시스템 알림에서 지정된 파일과 이벤트 조건에 해당하는 변경을 식별한다.
- 한 번의 파일 작업에서 발생한 중복 저수준 알림과 별개의 유효한 파일 이벤트를 구분한다.
- 별개의 유효 이벤트마다 실행 요청을 생성하여 공통 FIFO Queue 등록 기능으로 전달한다.
- File Event 감시는 Job 실행 여부와 무관하게 동작하고 이미 접수된 Run을 중복 제거하지 않는다.
```

---

#### 18. Run 로그 및 캡처 이미지 관리 구현

**Title**

```text
Run 로그 및 캡처 이미지 관리 구현
```

**Body**

```markdown
- `data/logs/`에 Run별 상세 실행 로그를 저장하고 Run 및 Step과 연계한다.
- Step 실행 결과, 실패 원인 및 이미지 검색 결과 등 실행에 필요한 로그 정보를 기록한다.
- 실행 과정에서 저장할 화면 캡처 이미지를 PNG로 관리한다.
- 캡처 이미지는 `data/history/screenshots/` 아래에서 해당 Run 및 Step과 연결하여 조회할 수 있도록 한다.
- 현재 Job이 변경되거나 삭제되어도 기존 Run의 로그 및 캡처 정보를 유지한다.
- 등록 이미지 원본의 영구 이력용 사본은 생성하지 않고 실행 관련 화면 캡처와 구분한다.
```

---

#### 19. 실행 이력 조회 및 삭제 구현

**Title**

```text
실행 이력 조회 및 삭제 구현
```

**Body**

```markdown
- Job별 및 Run별 실행 이력과 현재 상태를 SQLite에서 조회한다.
- Run의 요청·시작·종료 시간, 실행 소요 시간, Trigger 및 실패 정보를 제공한다.
- 실제 사용한 Job JSON과 해당 Snapshot 기준의 Step 실행 순서 및 결과를 조회한다.
- 현재 Job 또는 Step이 변경·삭제된 경우에도 보존된 실행 기록과 관련 로그·캡처 정보를 조회할 수 있도록 한다.
- 종료된 Run의 이력 및 해당 Run에 속한 로그·캡처 파일을 수동으로 삭제하는 기능을 구현한다.
- `queued`/`running` Run의 일반 이력 삭제를 차단하며 자동 삭제는 수행하지 않는다.
```

### Phase 4. REST API

#### 20. Core REST API 서버 구현

**Title**

```text
Core REST API 서버 구현
```

**Body**

```markdown
- Rust Core에 Axum 기반 HTTP REST API 서버를 구성한다.
- `config.toml`의 Bind 주소와 Port를 적용하며 기본 Bind 주소는 `0.0.0.0`을 사용한다.
- JSON 요청 및 응답, HTTP 상태와 공통 오류 응답 처리 구조를 구성한다.
- UI 및 외부 HTTP Client가 Core 연결 여부와 현재 실행 상태를 조회할 수 있는 API를 구현한다.
- Core의 Job 관리, Queue, Executor 및 이력 기능을 호출할 수 있도록 서버와 내부 모듈을 연결한다.
- 인증 없이 외부 PC 접속을 허용하는 기존 설계를 적용하고 신뢰할 수 있는 제한된 내부 네트워크에서 운용한다.
```

---

#### 21. Job 관리 API 구현

**Title**

```text
Job 관리 API 구현
```

**Body**

```markdown
- Core가 관리하는 Job의 목록 및 개별 Job 상세 정보를 조회하는 API를 구현한다.
- Job 생성 및 설정 수정 API를 구현하고 Step/Trigger 정의와 이미지 참조를 함께 처리한다.
- Job 삭제 및 활성화·비활성화 상태 변경 API를 구현한다.
- Job ID 불변 정책과 Step/Trigger UUID 유지 및 복제 정책을 설정 저장 기능과 연동한다.
- 잘못된 설정, 존재하지 않는 Job 및 ID 충돌에 대한 API 오류 응답을 처리한다.
- Job 정의 및 이미지 관리는 Core가 담당하도록 하며 UI에서 직접 파일을 수정하지 않는다.
```

---

#### 22. Job 실행 및 Queue API 구현

**Title**

```text
Job 실행 및 Queue API 구현
```

**Body**

```markdown
- UI의 Manual 실행과 외부 Client의 HTTP 실행 요청을 공통 Trigger 등록 기능으로 연결한다.
- SQLite에 `queued` Run이 등록된 뒤 고유 Run ID를 반환하고 Job 완료까지 HTTP 연결을 유지하지 않는다.
- Run ID 기준 현재 실행 상태 및 실행 결과 조회 API를 구현한다.
- 현재 실행 중인 Job/Step과 FIFO 대기 Queue를 조회하는 API를 구현한다.
- 실행 중인 Run의 중지 및 대기 Run의 취소를 요청하는 API를 구현한다.
- DB 등록 실패, 잘못된 Run ID 및 유효하지 않은 상태 전이에 대한 오류 응답을 처리한다.
```

---

#### 23. 이미지 관리 API 구현

**Title**

```text
이미지 관리 API 구현
```

**Body**

```markdown
- Job별 등록 이미지 목록 및 이미지 파일 조회 API를 구현하고 파일은 HTTP Binary로 제공한다.
- Multipart를 이용한 PNG 이미지 등록 및 Job 이미지 삭제 API를 구현한다.
- Core가 실행되는 Windows PC의 현재 전체 화면을 캡처하여 반환하는 API를 구현한다.
- 등록 이미지에 대한 전체 화면 Best Match 검색 테스트 API를 구현한다.
- 검색 테스트의 결과 좌표, 크기 및 Score와 미검출 또는 검색 오류를 반환한다.
- Job별 이미지 접근 경로, 파일 형식 및 존재 여부를 검증하고 관련 오류 응답을 처리한다.
```

---

#### 24. 실행 이력 API 구현

**Title**

```text
실행 이력 API 구현
```

**Body**

```markdown
- Job/Run별 실행 이력 목록과 개별 Run의 상세 조회 API를 구현한다.
- Run에서 실제 사용한 Job JSON과 Step별 실행 결과, 시간 및 오류 정보를 제공한다.
- 해당 Run의 상세 로그 조회 및 관련 화면 캡처 PNG 파일 조회 API를 구현한다.
- 종료된 Run 이력의 수동 삭제를 Core의 이력 관리 기능과 연결한다.
- `queued`/`running` Run의 이력 삭제 제한을 적용하고 존재하지 않는 Run 및 파일 오류를 응답으로 전달한다.
```

### Phase 5. Flutter UI

#### 25. Flutter UI 프로젝트 및 Core 연결 구현

**Title**

```text
Flutter UI 프로젝트 및 Core 연결 구현
```

**Body**

```markdown
- `ui/`에 Flutter Windows 데스크톱 프로젝트를 생성하고 Core REST API 호출 구조를 구성한다.
- Core IP 주소와 Port를 직접 입력하여 연결할 수 있는 화면을 구현한다.
- Core 상태 조회 API를 이용해 연결 성공·실패와 현재 연결 상태를 표시한다.
- HTTP/JSON 응답 및 네트워크 오류에 대한 공통 UI 처리 구조를 구성한다.
- 연결 종료 및 재연결 시 대상 Core의 현재 상태를 다시 조회한다.
- Core와 UI를 독립적으로 실행하며 UI 종료 또는 연결 해제가 Core의 자동화 동작에 영향을 주지 않도록 한다.
```

---

#### 26. Dashboard 및 실행 제어 UI 구현

**Title**

```text
Dashboard 및 실행 제어 UI 구현
```

**Body**

```markdown
- Job 목록, 활성화 여부, 등록된 Trigger와 마지막 실행 결과·시간을 표시한다.
- 현재 실행 중인 Run 및 Step 정보와 FIFO 순서의 대기 Run 목록을 표시한다.
- REST API Polling으로 실행 상태, Step 정보 및 Queue 상태를 갱신한다.
- Job 상세 및 편집 화면으로 이동할 수 있도록 연결하고 Job 수동 실행을 제공한다.
- 현재 Run의 중지 및 지정된 대기 Run의 취소 기능을 제공한다.
- 실행 요청 결과 및 API 오류를 표시하고 재연결 시 Core의 현재 상태를 반영한다.
```

---

#### 27. Job 관리 UI 구현

**Title**

```text
Job 관리 UI 구현
```

**Body**

```markdown
- Job 목록에서 Job 생성, 상세 조회, 수정 및 삭제 화면을 제공한다.
- Job 표시 이름, Job ID 및 활성화 상태를 확인하고 설정을 변경할 수 있도록 한다.
- 생성 이후 Job ID는 변경할 수 없도록 하고 표시 이름 수정과 구분한다.
- Step Editor, Trigger Settings 및 Image Manager를 현재 편집 Job과 연결한다.
- Core REST API를 이용하여 Job 정의를 저장하고 검증 오류 또는 저장 실패를 표시한다.
- Job 삭제·비활성화 시 대기 및 실행 중인 Run의 처리에는 Core의 기존 정책을 적용한다.
```

---

#### 28. Step Editor UI 구현

**Title**

```text
Step Editor UI 구현
```

**Body**

```markdown
- Step 목록을 List 기반으로 표시하고 위에서 아래로 실행되는 순서를 편집할 수 있도록 한다.
- Step 추가, 상세 설정 수정, 삭제 및 복제 기능을 구현한다.
- Drag & Drop으로 Step의 배열 순서를 변경하고 수정·재정렬 시 기존 UUID를 유지한다.
- 이미지 검색, 마우스 제어, 키보드 제어 및 Wait 등 Step 종류별 파라미터 입력 UI를 제공한다.
- Job별 이미지 참조, 유사도 임계값, Timeout, 화면 좌표 및 Offset 등 필요한 설정을 편집할 수 있도록 한다.
- Step 복제 시 새로운 UUID를 부여하는 Core 정책과 연동하고 설정 검증 결과 및 오류를 표시한다.
```

---

#### 29. Trigger 설정 UI 구현

**Title**

```text
Trigger 설정 UI 구현
```

**Body**

```markdown
- 현재 Job의 Trigger 목록을 표시하고 Manual, Interval, File Event, HTTP 종류를 설정할 수 있도록 한다.
- Trigger 추가, 수정, 삭제 및 복제 기능을 제공한다.
- Interval의 실행 주기와 File Event의 감시 파일 및 이벤트 종류를 입력할 수 있도록 한다.
- Trigger 수정 및 순서 변경 시 기존 UUID를 유지하고 복제 시 새로운 UUID를 부여하는 정책과 연동한다.
- 하나의 Job에 여러 Trigger를 설정할 수 있도록 Job 정의 저장 API와 연결한다.
- 설정값 및 Core 검증 오류를 표시한다.
```

---

#### 30. Image Manager UI 구현

**Title**

```text
Image Manager UI 구현
```

**Body**

```markdown
- 현재 Job의 등록 이미지 목록과 PNG 미리보기를 표시한다.
- 로컬 이미지 파일을 선택하여 Core의 해당 Job 리소스로 등록하고 등록 이미지를 삭제할 수 있도록 한다.
- Core가 실행되는 PC의 화면 캡처 이미지를 조회하고 필요한 영역을 선택하여 PNG로 등록한다.
- 등록 이미지에 대해 전체 화면 Best Match 검색 테스트를 요청하고 검출 위치, 크기, Score 또는 미검출 결과를 표시한다.
- Step Editor에서 현재 Job의 등록 이미지를 참조하고 이미지 중심점 또는 Offset을 설정할 수 있도록 연결한다.
- 이미지 등록·삭제·검색 요청의 Core 오류를 표시하고 Job별 리소스 목록을 갱신한다.
```

---

#### 31. Execution History UI 구현

**Title**

```text
Execution History UI 구현
```

**Body**

```markdown
- Job별 및 Run별 실행 이력 목록을 조회하고 실행 상태 및 Trigger, 요청·실행 시간, 소요 시간을 표시한다.
- 선택한 Run의 실제 사용 Job 정의와 Snapshot 기준 Step 실행 순서 및 실행 결과를 표시한다.
- Step별 실행 시간, 성공·실패 여부와 실패 원인을 표시한다.
- 해당 Run과 Step에 연결된 상세 로그 및 캡처 이미지 조회 기능을 구현한다.
- 현재 Job이 변경되거나 삭제된 경우에도 저장된 Run 정의를 기준으로 이력을 조회한다.
- 종료된 Run의 실행 이력 수동 삭제 기능을 제공하고 대기·실행 중인 Run은 일반 삭제 대상에서 제외한다.
```

### Phase 6. 통합 검증

#### 32. Windows 통합 검증 및 v0.1.0 완료

**Title**

```text
Windows 통합 검증 및 v0.1.0 완료
```

**Body**

```markdown
- Windows x86_64 환경에서 전체 화면 캡처, 다중 모니터·DPI 좌표 처리, Best Match 및 마우스·키보드 입력을 통합 검증한다.
- 실제 GUI 자동화 Job을 구성하여 Step 순차 실행, 이미지 검색 Timeout, 실패 시 Abort 및 Run별 중지·입력 정리를 확인한다.
- SQLite FIFO 등록 순서, 동일 Job 중복 요청, 동시 실행 1개 제한, 대기 취소 및 Core 재시작 시 미완료 Run 실패 처리를 확인한다.
- 실행 전 최신 Snapshot 로드, 실행 중 설정·이미지 변경 독립성 및 Job 삭제·비활성화·이미지 누락의 실패 정책을 확인한다.
- Manual, Interval, File Event 및 HTTP 실행과 Core 종료 기간 누락 실행 Skip 정책을 확인한다.
- Job/Step/Run 이력, 사용 Job 정의, 로그, 캡처 조회 및 종료 Run 수동 삭제를 확인한다.
- 제한된 내부 네트워크에서 UI 및 외부 HTTP Client 연동, UI 종료·재연결 시 Core 독립 동작을 확인한다.
- Core와 UI의 제품 버전을 `0.1.0`으로 일치시킨다.
```

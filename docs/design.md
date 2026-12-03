# Automation Studio

> 이미지 인식 기반 Job 자동화 플랫폼

| 항목 | 내용 |
| --- | --- |
| 프로젝트명 | Automation Studio |
| Repository | `automation-studio` |
| 대상 플랫폼 | Windows Desktop |
| 개발 구조 | Monorepo |
| Core | Rust |
| UI | Flutter / Dart |
| 초기 제품 버전 | `0.1.0` |
| 문서 상태 | 확정 설계 |

---

## 1. 프로젝트 개요

Automation Studio는 Windows 데스크톱에서 발생하는 반복적인 작업을 자동화하기 위한 소프트웨어이다.

사용자가 등록한 이미지를 현재 화면에서 검색하고, 검색된 위치를 기준으로 마우스와 키보드를 제어한다. 여러 동작을 하나의 Job으로 구성하여 수동 실행, 일정 주기, 파일 이벤트 또는 외부 HTTP 요청에 따라 실행할 수 있다.

Jenkins가 빌드, 테스트, 배포 등의 작업을 Job 단위로 관리하는 것처럼, Automation Studio는 GUI 기반 자동화 작업을 Job 단위로 관리한다. 대상 프로그램의 소스코드나 API에 직접 접근하지 않고도 화면 인식 및 운영체제 입력 제어를 통해 작업을 수행할 수 있다.

### 1.1 주요 기능

- 화면 캡처 및 등록 이미지 기반 위치 검색
- 마우스 이동, 클릭, 드래그 및 스크롤 제어
- 키보드 문자열 입력, 단일 키, 조합키 및 키 누름/해제 제어
- Job 및 Step의 생성, 수정, 삭제 및 순차 실행
- 수동, 주기, 파일 이벤트 및 HTTP 요청 기반 Job 실행
- FIFO 실행 큐 및 Job 실행 상태 관리
- Job별 이미지 리소스 관리
- 실행 이력, 로그 및 캡처 이미지 조회
- 독립적으로 실행되는 Core 및 REST API 기반 관리 UI

### 1.2 설계 원칙

- 자동화 동작과 런타임 데이터는 Rust Core에서 관리한다.
- Flutter UI는 Core에 연결하여 설정, 제어 및 상태 표시를 수행한다.
- Core는 UI의 실행 여부와 관계없이 동작한다.
- Python 런타임을 사용하지 않는다.
- Job 정의는 프로그램 코드와 분리한다.
- 한 번에 하나의 Job만 실행하며, 모든 Step은 정의된 순서대로 실행한다.
- 실행 큐와 실행 이력은 동일한 SQLite Job Run 데이터로 관리한다.
- 실행 시작 시 최신 Job 정의 및 이미지의 메모리 Snapshot을 생성하며, 실행 중에는 변경되지 않는다.
- Step 실패 시 해당 Job을 즉시 중단하고 실패 원인을 기록한다.
- 사용자가 Job과 리소스를 직접 관리하고 복사할 수 있도록 파일 기반 구조를 유지한다.

---

## 2. 시스템 아키텍처

```mermaid
flowchart TD
    UI["Automation Studio UI<br/>Flutter"]
    EXT["External HTTP Client"]

    subgraph CORE["Automation Studio Core - Rust"]
        API["REST API Server"]
        JM["Job Manager"]
        SCH["Interval Scheduler"]
        EVT["File Event Monitor"]
        DB["SQLite<br/>Job Runs: FIFO Queue / History"]
        EX["Job Executor<br/>Single Run"]
        SNAP["Job Snapshot<br/>Definition / Images in Memory"]
        ST["Step Execution"]
        CAP["Screen Capture"]
        MAT["Image Matcher"]
        INP["Mouse / Keyboard Controller"]
        CFG["TOML / Job JSON / PNG"]
        FILES["Logs / Screenshots"]

        API <--> JM
        SCH --> JM
        EVT --> JM
        JM <--> CFG
        JM -->|Insert queued Run| DB
        DB -->|Oldest queued Run| EX
        EX -->|Load at start| SNAP
        CFG --> SNAP
        SNAP --> ST
        ST --> CAP
        CAP --> MAT
        MAT --> ST
        ST --> INP
        EX -->|State / Results / Definition| DB
        EX --> FILES
        API --> DB
        API --> FILES
    end

    UI <-->|HTTP / JSON| API
    EXT -->|HTTP| API
    CAP --> OS["Windows Desktop"]
    INP --> OS
```

### 2.1 Core

Rust로 구현하는 독립 실행형 자동화 엔진이다.

- Core 환경 설정 및 Job 정의 관리
- 이미지 리소스 관리
- Trigger 감시 및 실행 요청 생성
- SQLite 기반 FIFO 실행 큐 및 Run 상태 관리
- 실행 시작 시 Job Snapshot 생성 및 관리
- Job 및 Step 실행, 중지 및 오류 처리
- 화면 캡처, 이미지 검색 및 화면 좌표 계산
- Windows 마우스 및 키보드 제어
- 실행 상태, 실행 이력 및 로그 관리
- UI 및 외부 프로그램을 위한 REST API 제공

UI가 연결되지 않은 상태에서도 등록된 Trigger를 감시하고 Job을 실행한다.

### 2.2 UI

Flutter로 구현하는 독립 실행형 관리 프로그램이다.

- Core IP 주소 및 Port 입력과 연결
- Job 목록 조회 및 편집
- Step 목록 편집 및 실행 순서 관리
- Trigger 설정
- 이미지 등록, 조회 및 삭제
- Job 수동 실행 및 중지
- 실행 큐 및 실행 진행 상태 조회
- 실행 이력, 로그 및 캡처 이미지 조회

UI는 Core가 제공하는 REST API를 이용하며, 마우스 및 키보드 제어와 런타임 데이터의 직접 관리를 수행하지 않는다.

### 2.3 실행 구조

Core와 UI는 각각 독립적인 프로세스로 실행한다.

- Core는 UI 없이 단독으로 실행할 수 있다.
- Core와 UI는 사용자가 각각 실행한다.
- UI가 종료되거나 연결이 끊어져도 Core의 Job 실행 및 Trigger 감시는 유지된다.
- UI를 다시 실행하면 동작 중인 Core에 연결하여 현재 상태를 조회한다.
- Core의 중복 실행을 방지한다.
- Core 종료는 UI 종료와 구분하여 명시적으로 수행한다.

Core는 Windows에 로그인된 사용자의 데스크톱 세션에서 실행한다. 실제 데스크톱과 분리되는 일반 Windows Service(Session 0)에서 GUI 입력을 제어하는 방식은 사용하지 않는다.

### 2.4 운용 전제

- Core는 Windows 사용자가 로그온한 상태에서 실행한다.
- 사용자는 Job 실행에 필요한 데스크톱 세션을 유지하고 화면 잠금 및 절전 상태가 발생하지 않도록 운용 환경을 관리한다.
- 화면 잠금, 로그아웃, UAC 보안 데스크톱, 대상 프로그램의 권한 수준 및 원격 데스크톱 상태에 따라 화면 캡처와 입력 제어가 제한될 수 있다. 이러한 상황을 자동으로 복구하는 별도 기능은 제공하지 않는다.
- Core API는 인증 없이 신뢰할 수 있는 제한된 네트워크에서 사용한다(10.3절 참조).
- Trigger 발생 빈도와 큐 누적 상태는 사용자가 관리한다(7장, 8장 참조).

---

## 3. 개발 기술 스택

| 구분 | 기술 |
| --- | --- |
| 대상 운영체제 | Windows |
| 초기 대상 아키텍처 | x86_64 |
| 자동화 엔진 | Rust |
| 관리 UI | Flutter / Dart |
| Core API | HTTP REST API (Axum) |
| API 메시지 | JSON |
| 상태 갱신 | HTTP Polling |
| 이미지 전송 | HTTP Binary / Multipart |
| Core 환경 설정 | TOML |
| Job 정의 | JSON |
| 이미지 리소스 | PNG |
| 실행 큐 및 실행 이력 | SQLite (`rusqlite`, `bundled` feature) |
| 버전 관리 | Git / Monorepo |

---

## 4. Monorepo 구성

Core, UI 및 문서를 하나의 Repository에서 관리한다.

```text
automation-studio/
├── docs/
├── core/
├── ui/
├── .gitignore
└── README.md
```

| 디렉터리 | 역할 |
| --- | --- |
| `docs/` | 프로젝트 설계 문서, API 및 개발 문서 |
| `core/` | Rust 기반 자동화 엔진 |
| `ui/` | Flutter 기반 관리 프로그램 |

Core와 UI는 각각 독립적인 프로젝트 및 빌드 환경을 사용한다.

사용자 Job, 이미지, DB, 실행 로그 등 실제 런타임 데이터는 소스코드와 분리하여 관리한다.

---

## 5. 주요 개념

| 개념 | 설명 |
| --- | --- |
| Job | 하나의 목적을 수행하기 위한 독립적인 자동화 작업 정의 |
| Step | Job 내부에서 순차적으로 실행되는 개별 동작 |
| Trigger | Job 실행 요청을 발생시키는 조건 또는 실행 방식 |
| Job Run | Job이 실제로 한 번 실행되는 인스턴스 |
| Run ID | 개별 Job 실행을 구분하는 UUID |
| Execution Queue | SQLite에서 `queued` 상태인 Job Run의 FIFO 대기열 |
| Job Snapshot | 실행 시작 시 로드한 Job 정의 및 이미지 리소스의 불변 메모리 사본 |
| Executor | Job과 Step을 실제로 실행하는 엔진 |
| Execution Context | 현재 Job Run에 속하는 이미지 검색 결과 및 실행 상태 |
| Image Asset | Job에서 사용하는 등록 이미지 |
| History | Job 및 Step의 실행 결과와 관련 로그 |

하나의 Job은 여러 Trigger와 여러 Step을 가질 수 있다. 동일한 Job이 여러 번 실행되더라도 각각의 실행 요청에 고유한 `run_id`를 부여한다.

```mermaid
flowchart LR
    A["Manual"] --> J["Job Run Request"]
    B["Interval"] --> J
    C["File Event"] --> J
    D["HTTP"] --> J
    J --> Q["SQLite: queued"]
    Q --> R["Start Run / Snapshot"]
    R --> S1["Step 1"]
    S1 --> S2["Step 2"]
    S2 --> SN["Step N"]
    SN --> H["SQLite: Run Result"]
```

### 5.1 Job 및 Step

Job은 이름, 식별자, 활성화 상태, Trigger 목록 및 순서가 정의된 Step 목록으로 구성한다.

Step은 화면 검색, 마우스 제어, 키보드 제어, 대기 등 하나의 개별 동작을 정의한다. Job은 Step 목록의 위에서 아래 방향으로 실행한다.

Job의 표시 이름과 고유 식별자를 구분한다. 동일 Job에 대한 여러 실행 요청은 각각 별개의 실행으로 관리한다.

### 5.2 Execution Context

이미지 검색 결과 등 실행 중에 생성되는 정보는 해당 Job Run 내부에서 관리한다. 다음 Step에서 앞선 Step의 이미지 검색 좌표를 사용할 수 있다.

이전 Run의 이미지 검색 좌표 및 실행 상태를 새로운 Run에 암묵적으로 재사용하지 않는다.

### 5.3 고유 ID 관리

| 대상 | ID 형식 | 관리 기준 |
| --- | --- | --- |
| Job | Slug (예: `sensor-connect`) | Job 디렉터리 이름과 `job.json`의 `id` 일치 |
| Step | UUID | 생성 시 발급하여 `job.json`에 저장 |
| Trigger | UUID | 생성 시 발급하여 `job.json`에 저장 |
| Run | UUID | 실행 요청마다 발급하여 SQLite에 저장 |
| FIFO 내부 순번 | 증가하는 정수 | SQLite 내부에서 등록 순서 판정에 사용 |

- Job ID는 생성 이후 변경하지 않는다. 표시 이름(`name`)은 변경할 수 있다.
- Step 및 Trigger의 설정 수정과 순서 변경 시 기존 ID를 유지한다.
- Step 또는 Trigger를 복제하는 경우 새로운 UUID를 부여한다.
- Job을 복사하여 같은 Core에 별개의 Job으로 등록할 때는 새로운 Job ID를 부여하고 디렉터리 이름 및 `job.json`의 `id`를 일치시킨다. 이때 새로 생성되는 Step 및 Trigger에는 새로운 UUID를 부여한다.
- 동일한 Job을 다른 PC로 그대로 이동하는 경우에는 동일 Job의 이동으로 취급할 수 있다. 대상 Core에 동일한 ID의 다른 Job이 존재하지 않는지 확인한다.
- Run ID는 실행 요청을 식별하며 FIFO 정렬 기준으로 사용하지 않는다. 실행 순서는 별도의 SQLite 내부 순번으로 판단한다.

---

## 6. 화면 인식 및 입력 제어

### 6.1 이미지 검색

사용자가 등록한 PNG 이미지를 Template로 사용하여 현재 Windows 화면에서 일치하는 위치를 검색한다. 실제 Run에서는 원본 PNG 파일이 아니라 실행 시작 시 Snapshot에 로드한 이미지 데이터를 사용한다.

```mermaid
flowchart TD
    A["Snapshot 이미지 사용"] --> B["전체 화면 캡처"]
    B --> C["이미지 매칭"]
    C --> D{"최고 유사도가 기준을 충족하는가?"}
    D -->|Yes| E["Best Match 위치 및 Score 반환"]
    D -->|No| F{"Timeout 도달?"}
    F -->|No| B
    F -->|Yes| G["Step 실패 / Job Abort"]
    E --> H["화면 좌표 계산"]
    H --> I["마우스 이동 및 클릭"]
```

| 항목 | 검색 정책 |
| --- | --- |
| 검색 범위 | 전체 화면 |
| 후보 선택 | Best Match |
| 중복 이미지 | 유사도가 가장 높은 후보 선택 |
| 동일 유사도 | 좌측 상단부터 검색한 순서의 첫 번째 후보 선택 |
| 매칭 판정 | 설정된 유사도 임계값 이상 |
| 미검출 | 설정된 Timeout 이내 재검색, 시간 초과 시 실패 |

Best Match는 임계값을 만족하는 첫 번째 후보가 아니라 전체 화면에서 가장 높은 유사도를 갖는 후보를 선택하는 방식이다. 별도의 검색 영역(ROI)은 설정하지 않는다.

등록 이미지가 화면의 여러 위치에서 동일하게 나타날 경우 정확한 대상을 식별하기 어려울 수 있다. 사용자는 버튼만 캡처하기보다 주변 텍스트, 배경 또는 고유한 UI 요소를 함께 포함하여 검색 대상이 충분히 구분되도록 이미지를 등록해야 한다.

### 6.2 이미지 검색 결과 및 좌표 처리

검색 결과는 화면 내 위치, 검출 이미지 크기 및 매칭 Score를 포함한다. 마우스 동작은 검색 결과를 기준으로 화면 좌표를 계산하여 수행한다.

개념적으로 다음 정보를 관리한다.

| 정보 | 설명 |
| --- | --- |
| X / Y | 검출 영역의 좌측 상단 화면 좌표 |
| Width / Height | 검출 영역의 크기 |
| Score | 이미지 매칭 유사도 |

마우스 위치는 이미지 중심 또는 이미지 내 지정된 Offset을 기준으로 계산할 수 있다. 주변 배경을 포함한 이미지를 등록하는 경우에도 실제 클릭할 지점을 구분할 수 있다.

화면 캡처 및 입력 제어 시 Windows의 화면 해상도, 다중 모니터, 음수 좌표, DPI 배율을 고려한다. Core의 화면 좌표와 UI에서 표시하는 논리 좌표를 혼용하지 않도록 한다.

등록 이미지와 현재 화면의 크기, 테마, 버튼 상태 등이 달라지면 검색 결과에 영향을 줄 수 있다. 매칭 Score는 실제 일치 확률을 의미하지 않는다.

### 6.3 마우스 및 키보드 제어

Core에서 운영체제의 입력 제어 기능을 이용하여 다음 동작을 수행한다.

| 구분 | 동작 |
| --- | --- |
| 마우스 | 이동, 좌클릭, 우클릭, 더블클릭, 버튼 누름/해제, 드래그, 스크롤 |
| 키보드 | 문자열 입력, 단일 키 입력, 키 누름/해제, 조합키 입력 |

마우스 이동과 클릭은 화면 좌표 및 이미지 검색 결과를 기준으로 수행한다. 문자열 입력과 단일 키 또는 조합키 입력은 구분한다.

---

## 7. Trigger 및 Scheduler

초기 Trigger는 다음 네 종류로 구성한다.

| Trigger | 식별자 | 설명 |
| --- | --- | --- |
| Manual | `manual` | UI에서 사용자 직접 실행 |
| Interval | `interval` | 설정한 시간 간격마다 실행 |
| File Event | `file_event` | 지정된 파일의 생성, 변경, 삭제 등 파일 이벤트 발생 시 실행 |
| HTTP | `http` | 외부 프로그램의 REST API 요청으로 실행 |

하나의 Job에 여러 Trigger를 등록할 수 있다. 모든 Trigger는 Job 실행 요청을 생성하고 동일한 FIFO 실행 큐에 등록한다. Trigger 자체가 직접 마우스 또는 키보드를 제어하지 않는다.

### 7.1 Interval

Core에서 설정된 시간 간격을 기준으로 Job 실행 요청을 생성한다. 이전 Job이 아직 실행 중이더라도 정상적으로 발생한 실행 요청은 큐에 등록한다.

### 7.2 File Event

설정된 파일과 이벤트 종류를 감시하며, 해당 조건을 충족하는 이벤트를 Job 실행 요청으로 변환한다.

Windows 파일 시스템에서는 한 번의 파일 생성 또는 저장 동작이 여러 저수준 알림으로 전달될 수 있다. 하나의 파일 변경에 대한 중복 알림과 서로 다른 파일 이벤트를 구분하여 실행 요청을 생성한다. 이는 이미 접수된 Job 실행 요청을 제거하거나 동일 Job의 중복 실행을 제한하는 정책이 아니다. 별개의 유효한 이벤트가 각각 실행 요청을 발생시킨 경우 모두 FIFO 큐에 등록한다.

### 7.3 실행 누락 처리

Core가 종료되어 있던 동안의 실행은 Skip 처리한다. Core 재시작 시 해당 시간 동안 누락된 실행 요청을 소급하여 생성하지 않는다.

Core가 정상 동작 중에 접수한 실행 요청의 큐 등록 정책은 실행 누락 처리와 구분한다. 이미 SQLite에 등록되어 있던 미완료 Run의 재시작 처리는 8.5절을 따른다.

### 7.4 Trigger와 실행 엔진의 분리

Scheduler 및 File Event Monitor는 Job 실행 여부와 관계없이 동작한다. Trigger가 발생한 경우 Job Manager가 실행 요청을 받아 SQLite에 `queued` 상태로 등록하고, Executor가 이를 순차적으로 처리한다.

각 실행 요청에는 요청 당시의 Trigger 식별자 및 종류를 기록한다. Job 또는 Trigger가 이후 수정되더라도 이미 접수된 실행 요청의 발생 원인은 유지한다. 대기 중인 Run이 사용하는 실행 정의는 실행 시작 시점의 최신 Job을 기준으로 한다.

---

## 8. Job 실행 정책

### 8.1 동시 실행 및 SQLite FIFO 큐

전체 Core에서 동시에 실행할 수 있는 Job은 최대 1개로 제한한다. 여러 Job이 마우스와 키보드를 동시에 제어하지 않도록 한다.

- 모든 실행 요청은 Job ID를 기준으로 개별 Run을 생성한다. 요청 접수 시에는 Job 정의나 이미지를 Snapshot으로 복제하지 않는다.
- Run ID(UUID)를 발급하고 SQLite에 `queued` 상태로 저장한다.
- 실행 큐와 실행 이력은 동일한 Job Run 레코드로 관리한다. 별도의 영속 큐를 두지 않으며 SQLite를 상태의 기준으로 사용한다.
- 등록 순서는 DB에서 부여하는 증가하는 정수 순번으로 관리한다. 요청 시간 또는 UUID의 정렬 순서를 FIFO 기준으로 사용하지 않는다.
- Executor는 `queued` 상태의 Run 중 등록 순번이 가장 작은 Run을 선택한다.
- 가장 오래된 `queued` Run의 선택과 `running` 상태 전이는 취소 등 다른 요청과 충돌하지 않도록 원자적으로 처리한다. 한 Run만 실행 권한을 획득하며, 이 시점에 실행 시작 시간을 기록한다.
- 현재 Run 종료 및 정리 후 다음 Run을 실행한다.
- 동일한 Job이 실행 중 또는 대기 중이더라도 추가 요청을 모두 개별 Run으로 등록한다. 큐 크기는 제한하지 않는다.

FIFO 등록 순서는 SQLite에 실행 요청이 정상 등록된 순서를 의미한다. 요청 접수 성공은 DB 기록이 완료된 뒤 반환한다.

예를 들어 Job A가 실행 중일 때 A, B, A, C의 요청이 순서대로 등록되면 현재 Job 종료 후 `A → B → A → C` 순서대로 실행한다. 각 A 요청에도 서로 다른 Run ID를 부여한다.

Trigger 발생 빈도와 큐 누적에 대한 관리는 사용자 운용 책임으로 한다. 저장 공간 부족이나 DB 기록 오류로 등록에 실패한 요청은 성공으로 반환하지 않는다.

### 8.2 Job Snapshot

대기 중인 Run이 실행 순서에 도달하여 실행 권한을 획득하면 해당 Job ID의 최신 Job 정의와 이미지 리소스를 로드하여 실행용 Snapshot을 생성한다. Snapshot 생성 및 검증이 완료되고 실제 사용 Job 정의가 DB에 기록된 뒤 첫 Step을 실행한다.

| 구분 | 적용 정책 |
| --- | --- |
| 큐 등록 시 | Run ID, Job ID, Trigger 등 요청 메타데이터 저장 |
| 실행 시작 시 | 최신 `job.json`과 실행에 필요한 PNG 이미지를 검증 및 메모리에 로드 |
| 실행 중 | Snapshot만 사용하고 원본 Job 정의 및 이미지의 변경은 반영하지 않음 |
| 실행 종료 시 | 해당 Run의 메모리 Snapshot 해제 |
| 실행 이력 | 실제 사용한 Job 정의(JSON) 저장. 등록 이미지의 영구 사본은 생성하지 않음 |

Job Snapshot 생성과 해당 Job 설정 및 이미지 리소스의 수정·삭제는 동시에 수행하지 않는다. Core는 같은 Job에 대한 잠금 등 동기화 수단으로 일관된 Snapshot을 확보한다. Snapshot 생성이 끝나면 잠금을 해제하며, Job 실행 전체 기간 동안 편집을 차단하지 않는다.

Snapshot 생성 시 Job 존재 여부, 활성화 여부, 정의의 유효성 및 참조 이미지의 존재·로딩 가능 여부를 확인한다. 검증 실패 시 입력 동작을 수행하지 않고 해당 Run을 `failed`로 기록한다.

| 변경 또는 예외 상황 | Run 처리 |
| --- | --- |
| 대기 중 Job 설정 변경 | 실행 시작 시 최신 설정 사용 |
| 대기 중 Job 이미지 변경 | 실행 시작 시 최신 이미지 사용 |
| 대기 중 Job 삭제 | 실행 순서 도달 시 `failed` 처리 |
| 대기 중 Job 비활성화 | 실행 순서 도달 시 `failed` 처리 |
| 실행 중 Job 설정 변경 | 현재 Snapshot으로 계속 실행 |
| 실행 중 Job 이미지 변경·삭제 | 현재 Snapshot으로 계속 실행 |
| 실행 중 Job 삭제 | 현재 Snapshot으로 계속 실행 |
| 실행 시작 시 이미지 누락 또는 로드 실패 | `failed` 처리 |

Job 수정, 비활성화 또는 삭제만으로 기존 대기 Run을 일괄 제거하지 않는다. Executor가 실행 시작 시 최신 상태를 검증하고 결과를 기록한다. 실행 중인 Run을 중지하려면 별도의 Run 중지 요청을 사용한다.

다음은 Snapshot 적용 시점의 예이다.

```text
실행 요청 접수       Job A 정의 v1 → queued (Job ID 저장)
대기 중 정의 변경    Job A 정의 v2
실행 시작            v2 Snapshot 생성 및 Job 정의 이력 기록
실행 중 정의 변경    Job A 정의 v3 (현재 Run은 v2 유지)
실행 종료            결과 저장 및 메모리 Snapshot 해제
```

예시의 v1, v2, v3는 설정 변경 시점을 설명하기 위한 구분이다. 실행 이력에는 실제 사용한 Job JSON을 저장하지만 이미지 원본의 영구 복제는 하지 않으므로 과거 실행 당시의 이미지까지 완전히 복원하는 것은 보장하지 않는다.

### 8.3 Step 실행 및 실패 처리

Job은 Snapshot의 Step 목록 순서대로 실행하며, 모든 Step이 정상 완료되면 `success`로 처리한다.

Step 실패 처리 방식은 Abort로 통일한다.

- Step 실패 시 해당 Job을 즉시 중단한다.
- 실패한 Step 이후의 Step은 실행하지 않는다.
- 실패한 Step의 ID, 실행 순서 및 오류 원인을 실행 이력에 기록한다.
- Run 상태를 `failed`로 변경한다.
- 현재 Run의 정리를 완료한 뒤 큐에 대기 중인 다음 Run을 실행한다.

이미지 검색 Timeout, 잘못된 설정 또는 입력 제어 실패 등은 실패 원인으로 기록한다.

```mermaid
flowchart TD
    A["실행 요청"] --> B["SQLite: queued 등록"]
    B --> C{"Executor 사용 가능?"}
    C -->|No| W["FIFO 대기"]
    W --> C
    C -->|Yes| D["가장 오래된 Run 선택 / running 전이"]
    D --> S["Job 및 이미지 검증 / Snapshot 생성"]
    S --> V{"검증 성공?"}
    V -->|No| G["Failed"]
    V -->|Yes| P["사용 Job 정의 기록"]
    P --> E["Step 실행"]
    E --> F{"실행 결과"}
    F -->|실패| G
    F -->|취소| H["Cancelled"]
    F -->|성공| I{"다음 Step 존재?"}
    I -->|Yes| E
    I -->|No| J["Success"]
    G --> K["입력 정리 / Snapshot 해제 / 결과 기록"]
    H --> K
    J --> K
    K --> C
```

### 8.4 실행 상태

| 상태 | 설명 |
| --- | --- |
| `queued` | SQLite에 등록되어 실행 대기 중 |
| `running` | Executor가 실행 권한을 획득하여 실행 준비 또는 Step 실행 중 |
| `success` | 모든 Step 정상 완료 |
| `failed` | 실행 시작 검증 실패, Step 실패 또는 Core 재시작으로 인한 미완료 Run 실패 처리 |
| `cancelled` | 사용자에 의해 실행 또는 대기 요청 취소 |

Run의 상태 변경과 실행 관련 시간 및 결과는 SQLite에 반영한다. Job의 활성화 여부는 Job 설정의 상태이며 개별 Run의 실행 상태와 구분한다.

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> running: 실행 시작
    queued --> failed: Core 재시작
    queued --> cancelled: 대기 취소
    running --> success: 모든 Step 완료
    running --> failed: 검증 또는 실행 실패, Core 재시작
    running --> cancelled: 중지 요청
    success --> [*]
    failed --> [*]
    cancelled --> [*]
```

`success`, `failed`, `cancelled`는 종료 상태이다. 종료된 Run을 다시 `queued`로 변경하지 않는다. 동일 Job을 다시 실행하면 새로운 Run ID를 발급한다.

### 8.5 Core 재시작 처리

Core가 시작되면 Executor와 Trigger 감시를 시작하기 전에 SQLite의 미완료 Run을 정리한다.

- 이전 Core 실행에서 남아 있는 `queued`, `running` 상태의 모든 Run을 `failed`로 변경한다.
- 실패 원인에 Core 재시작으로 인한 미완료 상태였음을 기록하고 종료 시간을 기록한다.
- 실행을 시작하지 않은 Run의 실제 시작 시간은 기록하지 않는다.
- 이미 저장된 실행 결과와 사용 Job 정의는 보존한다.
- 실패 처리된 Run은 자동으로 재실행하지 않는다.
- 정리 완료 후 정상적인 요청 접수, Trigger 감시 및 FIFO 실행을 시작한다.

재시작 때문에 실패 처리된 Run은 실행 전 대기 상태였을 수도 있고, 실제 GUI 동작을 일부 수행한 상태였을 수도 있다. 따라서 `failed` 상태가 대상 프로그램에서 아무 동작도 발생하지 않았음을 보장하지 않는다. Core 종료 기간에 발생했을 실행 요청의 누락은 7.3절에 따라 소급 생성하지 않는다.

### 8.6 실행 중지 및 입력 정리

중지는 개별 Run 단위로 제공한다.

- UI 또는 외부 API에서 Run ID를 지정하여 실행 중인 Run의 중지 또는 대기 중인 Run의 취소를 요청할 수 있다.
- 대기 중인 Run을 취소하면 `cancelled` 상태로 기록하고 실행하지 않는다.
- 실행 중인 Run은 중지 요청을 확인하여 추가 입력 및 Step 실행을 중단한다. 실행 준비, 이미지 검색 및 대기 Step 수행 중에도 중지 요청을 확인할 수 있어야 한다.
- Run이 성공, 실패 또는 취소로 종료되는 경우 자동화 과정에서 누른 상태로 유지한 키와 마우스 버튼을 가능한 범위에서 해제한다. 사용자 입력까지 임의로 해제하지 않도록 자동화가 제어한 입력 상태를 관리한다.
- 입력 정리 및 Snapshot 해제를 수행하고 결과를 기록한 후 다음 Run을 실행한다.

이미 대상 프로그램에서 수행된 동작은 자동으로 되돌리지 않는다. Core 강제 종료 등 정리 코드를 실행할 수 없는 상황에서는 입력 상태 정리가 보장되지 않는다. 전체 자동화에 대한 일괄 Emergency Stop 기능은 초기 범위에 포함하지 않는다.

---

## 9. 설정 및 런타임 데이터

### 9.1 저장 방식

| 데이터 | 저장 형식 |
| --- | --- |
| Core 환경 설정 | `config.toml` |
| Job 정의 | Job별 `job.json` |
| 등록 이미지 | PNG 파일 |
| 실행 큐, 실행 상태 및 실행 이력 | `history.db` (SQLite) |
| 상세 로그 | 별도 로그 파일 |
| 실행 관련 캡처 이미지 | 별도 PNG 파일 |

### 9.2 런타임 데이터 경로

Core 실행 파일이 위치한 디렉터리의 `data/`를 사용한다. Windows AppData는 사용하지 않는다.

```text
<Core EXE Directory>/
├── automation-studio-core.exe
└── data/
    ├── config.toml
    ├── jobs/
    │   ├── sensor-connect/
    │   │   ├── job.json
    │   │   └── images/
    │   │       ├── connect.png
    │   │       ├── ip_address.png
    │   │       └── connected.png
    │   └── data-collection/
    │       ├── job.json
    │       └── images/
    │           └── start.png
    ├── history/
    │   ├── history.db
    │   └── screenshots/
    └── logs/
```

- 경로 계산 기준은 현재 작업 디렉터리(CWD)가 아니라 Core 실행 파일 위치(`std::env::current_exe()`)이다.
- 필요한 데이터 디렉터리는 최초 실행 시 Core에서 생성한다.
- Core 실행 파일 위치에 데이터 저장을 위한 쓰기 권한이 필요하다.
- 런타임 데이터의 관리 주체는 Core이며 UI는 REST API를 이용하여 접근한다.

### 9.3 Core 환경 설정

`config.toml`에는 Core 동작에 필요한 환경 설정을 저장한다. REST API의 Bind 주소와 Port를 포함한다.

기본 Bind 주소는 `0.0.0.0`이며, Port는 환경 설정에서 지정한다.

### 9.4 Job 정의

Job 설정은 JSON 파일로 저장하며 설정 형식의 식별을 위해 `schema_version` 필드를 사용한다.

UI에서 Job을 등록하거나 수정하면 Core가 설정 및 이미지 참조를 검증하여 해당 Job의 `job.json`에 저장한다. Job ID는 디렉터리 이름과 일치하며, Step 및 Trigger는 UUID 형식의 `id` 필드를 가진다. Step 배열의 순서가 실제 실행 순서가 되며 순서 변경 시에도 기존 Step ID를 유지한다.

다음은 확정된 저장 구조와 순차 실행 방식을 설명하기 위한 Job JSON 예시이다. 예시의 Step 필드와 숫자는 설정 구조를 설명하기 위한 값이다.

```json
{
  "schema_version": 1,
  "id": "sensor-connect",
  "name": "Sensor Connect",
  "enabled": true,
  "triggers": [
    {
      "id": "c8de48fd-a5c2-4c29-95f1-99a32d4f17cb",
      "type": "manual"
    },
    {
      "id": "502b88cb-23b2-421c-b4e7-bceae83e2ce0",
      "type": "interval",
      "seconds": 300
    }
  ],
  "steps": [
    {
      "id": "1cfa4883-deed-4eac-b9be-31049f31243a",
      "type": "find_image",
      "image": "images/connect.png",
      "confidence": 0.95,
      "timeout_ms": 5000
    },
    {
      "id": "f5ab4d70-cc6a-4e9b-9e8d-a29fd8df329e",
      "type": "mouse_click",
      "target": "last_match",
      "button": "left"
    },
    {
      "id": "e02e9216-9ec6-4f1d-a156-039d663b9f18",
      "type": "wait",
      "duration_ms": 1000
    },
    {
      "id": "bd827e53-f47b-4cea-95a0-a80b6592f82d",
      "type": "find_image",
      "image": "images/connected.png",
      "confidence": 0.95,
      "timeout_ms": 10000
    }
  ]
}
```

이 예시는 실제 특정 프로그램에서 검증된 Job이 아니라 개념 설명용이다.

### 9.5 이미지 리소스 및 파일 관리

이미지는 Job별로 독립 관리한다.

- 각 Job의 `images/` 디렉터리에 PNG 파일을 저장한다.
- Job 정의에서는 `images/connect.png`와 같은 상대 경로를 사용한다.
- 다른 Job의 이미지 변경이나 삭제가 해당 Job의 리소스에 영향을 주지 않도록 한다.
- 이미지 등록 및 삭제는 Core가 관리한다.
- 이미지 경로는 해당 Job의 `images/` 디렉터리 내부만 참조한다.
- Job 정의 및 이미지 변경은 Snapshot 생성과 동기화한다(8.2절 참조).

Job 백업 및 다른 PC로의 이동은 해당 Job 디렉터리를 직접 복사하는 방식으로 수행한다. 설정과 이미지가 일관되게 복사되도록 Core가 종료된 상태에서 복사하는 것을 권장한다. 별개의 Job으로 복사하는 경우 5.3절의 고유 ID 관리 규칙을 적용한다.

---

## 10. Core와 UI 통신

### 10.1 통신 구조

Core는 HTTP REST API 서버로 동작하며, Flutter UI와 외부 프로그램은 HTTP Client로 연결한다.

| 항목 | 내용 |
| --- | --- |
| Server | Rust Core (Axum) |
| Client | Flutter UI 및 외부 HTTP Client |
| 데이터 포맷 | JSON |
| 상태 갱신 | Polling |
| 이미지 전송 | HTTP Binary / Multipart |
| Bind 주소 | `0.0.0.0` |
| Port | `config.toml`에서 설정 |
| UI 접속 방식 | IP 주소 및 Port 직접 입력 |
| 외부 PC 접속 | 허용 |
| 인증 및 로그인 | 사용하지 않음 |

### 10.2 API 기능 범위

| 분류 | 주요 기능 |
| --- | --- |
| Core | 연결 상태 및 현재 실행 상태 조회 |
| Job | 목록 조회, 상세 조회, 등록, 수정, 삭제 및 활성화 상태 관리 |
| Image | 이미지 등록, 조회, 삭제, 화면 캡처 및 이미지 검색 테스트 |
| Execution | Job 실행 요청, 실행 중지, 대기 요청 취소 및 큐 조회 |
| History | Job 및 Step 실행 결과, 로그와 캡처 이미지 조회, 실행 이력 수동 삭제 |

Job 실행 요청은 실행이 완료될 때까지 HTTP 연결을 유지하지 않는다. Core가 실행 요청을 접수하면 SQLite에 `queued` Run을 등록한다. DB 등록에 성공한 뒤 해당 `run_id`(UUID)를 반환한다. UI 또는 외부 Client는 Run ID를 이용하여 실행 상태 및 결과를 조회한다.

UI는 Polling을 이용하여 Job 실행 상태, Step 진행 상황, 실행 큐 및 로그를 갱신한다. 재연결 시 Core의 현재 상태를 다시 조회한다.

### 10.3 접근 및 운영 시 주의사항

Core API는 외부 PC에서 연결할 수 있도록 구성한다. 초기에는 별도의 인증 및 로그인 절차를 사용하지 않는다.

따라서 네트워크에서 Core API에 접근할 수 있는 모든 Client가 Job을 조회, 등록, 수정, 실행할 수 있으며 화면 캡처와 입력 제어도 가능하다. 신뢰할 수 있는 제한된 내부 네트워크에서만 사용한다. Windows 방화벽 등을 통해 접근 가능한 네트워크 범위를 제한하고 인터넷에 직접 노출하지 않는다.

---

## 11. Flutter UI 구성

### 11.1 Core Connection

UI에서 Core의 IP 주소와 Port를 입력하여 연결한다. 연결 상태를 표시하고 연결 이후에는 해당 Core가 관리하는 Job 및 실행 정보를 조회한다.

### 11.2 Dashboard

Jenkins와 유사하게 Job 목록을 중심으로 구성한다.

- Job 목록 및 활성화 상태
- 등록된 Trigger
- 마지막 실행 결과 및 실행 시간
- 현재 실행 중인 Job 및 Step
- 대기 중인 Job Run 목록
- Job 등록, 수정, 삭제 및 수동 실행
- 실행 중지 및 대기 요청 취소

### 11.3 Job Editor

List 기반으로 Step을 편집한다. 리스트의 위에서 아래 방향이 실제 Job 실행 순서와 일치한다.

```text
Job: Sensor Connect

  1. Find Image       connect.png
  2. Mouse Click      Image Center
  3. Wait             1000 ms
  4. Find Image       connected.png

  [+ Add Step]                      [Save] [Run]
```

| 기능 | 설명 |
| --- | --- |
| Add | Step 추가 |
| Edit | Step 상세 설정 수정 |
| Delete | Step 삭제 |
| Duplicate | Step 복제 |
| Reorder | Drag & Drop 방식으로 실행 순서 변경 |

Step 수정 및 순서 변경은 기존 Step ID를 유지하며 복제 시 새로운 UUID를 부여한다. 실행 중인 Run의 Step에는 변경을 반영하지 않는다.

### 11.4 Image Manager

현재 편집 중인 Job의 이미지 리소스를 관리한다.

- 이미지 파일 첨부 및 등록
- 화면 캡처 이미지 확인 및 필요한 이미지 선택
- 등록 이미지 미리보기
- 이미지 검색 테스트 및 결과 확인
- 이미지 삭제

### 11.5 Trigger Settings

Job에 등록된 Manual, Interval, File Event 및 HTTP Trigger를 설정한다. Trigger의 기존 ID는 수정 및 순서 변경 시 유지하고 복제 시 새로운 UUID를 부여한다.

### 11.6 Execution History

Job 및 Run 단위 실행 결과를 조회하고, 각 Step의 실행 여부, 결과, 소요 시간 및 실패 원인을 확인한다. 해당 Run에서 사용한 Job 정의를 기준으로 결과를 조회하며 현재 Job이 변경되거나 삭제된 경우에도 기존 이력을 확인할 수 있다. 관련 상세 로그 및 캡처 이미지도 조회할 수 있다.

종료된 Run의 실행 이력은 UI에서 수동으로 삭제할 수 있다.

---

## 12. 실행 이력 및 로그

### 12.1 SQLite 기반 실행 큐 및 이력

실행 큐와 실행 이력은 동일한 SQLite 파일 DB로 관리한다. 별도의 DB 서버 설치는 필요하지 않다.

- DB 파일: `data/history/history.db`
- 관리 주체: Rust Core
- SQLite 라이브러리: `rusqlite` (`bundled` feature)

Job Run 레코드는 실행 요청 접수부터 종료까지 유지하며, 실행 큐는 해당 데이터 중 `queued` 상태인 Run의 집합이다. 실행 결과에 따라 별도의 이력 데이터로 이동시키지 않고 동일 Run의 상태를 갱신한다.

Job 및 Step의 실행 결과와 메타데이터, 실제 실행에 사용한 Job 정의는 DB에 저장한다. 상세 로그 및 관련 스크린샷은 파일로 관리한다. Job 정의와 Step 및 Trigger 식별 정보는 현재 Job의 변경·삭제와 독립적으로 이력에 남긴다.

### 12.2 Job Run 기록

| 항목 | 설명 |
| --- | --- |
| 내부 순번 | SQLite의 증가하는 정수 ID. FIFO 순서 관리용 |
| Run ID | 실행 요청마다 발급되는 UUID |
| Job ID | 실행 대상 Job의 Slug |
| Trigger ID | 실행 요청을 발생시킨 등록 Trigger의 UUID |
| Trigger Type | 요청 당시의 실행 원인 (`manual`, `interval`, `file_event`, `http`) |
| Status | 현재 또는 최종 실행 상태 |
| Job Snapshot | 실행에 사용한 Job 정의(JSON) |
| Requested At | 실행 요청 등록 시간 |
| Started At | 실제 실행 시작 시간 |
| Finished At | 실행 종료 또는 실패·취소 처리 시간 |
| Duration | 실제 실행 소요 시간 |
| Error | 실패 원인 및 관련 Step 정보 |

Job Run은 실행 요청 접수 시 생성하고 상태 변경 시 동일 레코드를 갱신한다. `run_id`는 고유해야 하며 FIFO 순번은 Run ID와 분리한다.

FIFO 선택에는 증가하는 SQLite 내부 정수 ID를 사용한다. 다음은 조회 원리를 설명하는 SQL 예시이다.

```sql
SELECT *
FROM job_runs
WHERE status = 'queued'
ORDER BY id ASC
LIMIT 1;
```

실제 Executor에서는 선택과 실행 권한 획득을 원자적으로 처리한다. SQL 예시는 최종 DB 스키마를 정의하는 것이 아니다.

Job Snapshot 필드에는 실행 시작 시 로드한 실제 Job 정의를 저장한다. Snapshot 생성 전에 실패하거나 취소되면 해당 값이 없을 수 있다. 실행 권한을 획득하기 전에 실패하거나 취소된 Run에는 실제 시작 시간과 실행 소요 시간을 기록하지 않는다. Trigger ID 및 종류는 요청 접수 당시 정보를 유지하며 현재 Job이나 Trigger의 변경에 따라 수정하지 않는다.

등록 이미지 원본은 실행 이력에 영구 복제하지 않는다. 실행 중 필요한 화면 캡처와 등록 이미지의 이력용 복제는 구분한다.

### 12.3 Step 기록

- 소속 Run ID(UUID) 및 Step ID(UUID)
- 실행 Snapshot을 기준으로 한 Step 실행 순서
- Step 실행 시작 및 종료 시간과 소요 시간
- Step 실행 결과 및 실패 원인
- 관련 이미지 매칭 결과, 상세 로그 또는 캡처 이미지 정보

Step 실행 결과는 해당 Run에서 사용한 Job 정의의 Step ID와 연결한다. Job 정의가 이후 변경되거나 Step이 재정렬되어도 과거 실행 순서 및 결과는 변경하지 않는다.

### 12.4 보존 정책

실행 이력, 로그 및 캡처 이미지는 자동으로 삭제하지 않는다. UI에서 종료된 Run의 실행 이력을 수동으로 삭제할 수 있다. `queued` 및 `running` 상태의 Run은 실행 큐와 상태 관리에 필요하므로 일반 이력 삭제 대상으로 처리하지 않고 개별 Run 취소 또는 중지 기능을 사용한다.

---

## 13. 사용 시나리오

### 13.1 프로그램 자동 연결

Trigger: Manual 또는 Interval

1. Connect 버튼을 검색한다.
2. 검색 결과의 지정 위치를 클릭한다.
3. IP 주소 입력 영역을 검색하고 클릭한다.
4. 필요한 IP 주소를 입력한다.
5. Enter 키를 입력한다.
6. 연결 완료 상태 이미지를 검색한다.
7. Job 실행 결과를 기록한다.

### 13.2 주기적인 데이터 수집

Trigger: Interval

1. 데이터 수집 버튼을 검색하고 클릭한다.
2. 지정된 시간 동안 대기한다.
3. 저장 버튼을 검색하고 클릭한다.
4. 파일 이름을 입력하고 저장 동작을 수행한다.
5. 저장 완료 상태를 확인한다.
6. Job 실행 결과를 기록한다.

### 13.3 파일 이벤트 기반 작업

Trigger: File Event

1. 지정된 파일에 설정된 이벤트가 발생한다.
2. 조건을 충족하는 파일 이벤트의 실행 요청을 SQLite 큐에 추가한다.
3. 현재 Job이 종료되고 실행 순서가 되면 최신 Job Snapshot을 생성하여 대상 화면의 이미지를 검색한다.
4. 설정된 마우스 및 키보드 동작을 수행한다.
5. Job 실행 결과를 기록한다.

### 13.4 외부 프로그램에서 Job 실행

Trigger: HTTP

1. 외부 프로그램이 Core REST API를 통해 지정 Job의 실행을 요청한다.
2. Core가 요청을 SQLite FIFO 큐에 등록하고 DB 저장 성공 후 Run ID를 반환한다.
3. 실행 순서가 되면 최신 Job Snapshot을 생성하여 Job을 수행한다.
4. 외부 프로그램은 Run ID로 상태 및 실행 결과를 조회한다.

모든 시나리오에서 Step 실패 시 해당 Job을 중단하고 실패 원인을 기록한 뒤 큐의 다음 Job을 실행한다.

---

## 14. 개발 및 검증 범위

Rust Core의 핵심 동작부터 구현하고, 이후 REST API 및 Flutter UI를 연동한다.

| 단계 | 개발 범위 |
| --- | --- |
| Core 기본 동작 | Windows 화면 캡처, 전체 화면 Best Match 검색, 마우스 및 키보드 제어 |
| Job 실행 엔진 | JSON Job 정의 로딩, Job Snapshot, 고유 ID 관리, 순차 실행, 실행 상태 및 중지 처리, SQLite FIFO 큐, 중복 요청 허용, Abort, 재시작 시 미완료 Run 실패 처리 |
| Trigger | Manual, Interval, File Event, HTTP 및 실행 누락 Skip |
| 데이터 관리 | EXE 기준 런타임 데이터 경로, Job별 PNG 이미지, SQLite 기반 큐 및 실행 이력, 실행 Job 정의 보존, 로그 및 캡처 이미지 |
| API 및 UI | REST API, 원격 Core 연결, Polling, Job Editor, 이미지 관리 및 실행 이력 조회 |

검증 시 다음 사항을 중점적으로 확인한다.

- Windows 화면 캡처, 등록 이미지 검색 및 실제 마우스 좌표의 일치 여부
- 화면 해상도 및 DPI 배율, 다중 모니터에서의 좌표 처리
- 동일 이미지가 여러 개 존재할 때 Best Match 및 동률 처리
- 유사도 기준 미충족 및 이미지 검색 Timeout에 따른 Job 실패 처리
- 마우스 이동, 클릭, 드래그, 문자열 입력 및 키보드 조합키
- Step 실행 순서 및 실패 이후 Step 미실행
- 전체 Job 동시 실행 제한, SQLite의 FIFO 등록 순서 및 동일 Job 중복 요청 처리
- DB 등록 완료 후 Run ID 반환, 실행 상태 갱신 및 대기 취소와 실행 시작 간 충돌 방지
- Manual, Interval, File Event 및 HTTP 실행 요청의 큐 등록
- 파일 시스템 중복 알림과 별개 유효 이벤트의 구분
- Core 종료 기간의 실행 누락 Skip 및 Core 재시작 시 `queued`, `running` Run의 실패 처리와 재실행 방지
- 대기 중 Job 및 이미지 수정 시 최신 설정 사용, 실행 중 수정·삭제 시 Snapshot 유지
- 대기 중 Job 삭제·비활성화 및 실행 시작 시 이미지 누락에 대한 실패 처리
- Snapshot 생성과 설정·이미지 변경의 동기화, Run 종료 시 메모리 해제 및 사용 Job 정의 보존
- Job ID 유지 및 Step/Trigger 수정·순서 변경·복제 시 UUID 관리, 요청별 Run ID 고유성
- 대기 중 취소 및 이미지 검색·대기 Step 중 중지, 성공·실패·취소 시 자동화 입력 상태 정리
- Job 및 이미지 상대 경로와 Core EXE 기준 데이터 저장 경로
- UI 종료 이후 Core 유지 및 재연결 시 상태 조회
- 외부 Client의 REST API 연결 및 실행 상태 조회
- 실행 이력 DB, 로그 및 캡처 이미지 기록, 현재 Job 변경·삭제 후에도 과거 실행 이력 조회
- 실행 이력 자동 삭제 없음 및 종료 Run의 수동 삭제

---

## 15. 버전 관리

Core와 UI는 제품 단위의 통합 버전으로 관리한다.

| 항목 | 정책 |
| --- | --- |
| 버전 형식 | Semantic Versioning (`MAJOR.MINOR.PATCH`) |
| 초기 제품 버전 | `0.1.0` |
| Git Tag | `v0.1.0` 형식 |
| Core / UI 버전 | 동일한 제품 버전 유지 |

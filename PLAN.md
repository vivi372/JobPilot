# [전체 개발 실행 플랜] 구직 보조 프로그램 (v1)

## 1. 개요 및 실행 원칙

본 플랜은 1인 개인 사용 목적에 최적화된 경량 개발 로드맵이다. 불필요한 운영용 공수(통합/E2E 테스트, Swagger 문서화 등)와 퍼블리싱(UI 마크업/스타일링) 작업을 전면 배제하며, 실제 채용 사이트의 원본 응답 덤프 수집 및 파싱 규칙을 사전 확정하는 **'스파이크(Spike) 구간'**을 도입하여 실패 없는 크롤러 구현을 보장한다.

모든 단위 태스크는 Google Antigravity `/teamwork` 모드에서 코디네이터(오케스트라 AI)에게 단일 프롬프트로 일괄 전달할 수 있는 **'초경량 자립형 단위(Micro-Task)'**로 분할 실행된다.

---

## 2. 전체 진행 체크리스트 (Progress Checklist)

### Phase 1: DB & 기반 인프라
- [x] **Task 01**: 프로젝트 뼈대 & 로깅/에러 인프라 세팅 (Tauri v2 + Axum)
- [x] **Task 02**: SQLite DDL 생성 & CRUD 리포지토리

### Phase 2: 3사 실측 파싱 검증 & 크롤러 구축
- [x] **Task 03**: 3사 원본 응답 덤프 수집 & 파싱 규칙 확정 (Spike & Fixtures)
- [x] **Task 03-B**: 3사 공고 상세 페이지 덤프 수집 & 파싱 규칙 확정 (Detail Spike)
- [x] **Task 04**: 사람인(GET), 잡코리아(POST), 인크루트(GET) 크롤러 모듈 완성

### Phase 3: 필터링 & 랭킹 엔진
- [x] **Task 05**: Rust 1차 하드 룰 컷 & RRF 앙상블 랭킹 서비스
- [x] **Task 06**: Gemini API 연동 LLM 다중 검색어 증강 모듈

### Phase 4: 연동 & 프론트엔드 데이터 바인딩
- [x] **Task 07**: Axum 로컬 세션 서버 & Tampermonkey 브라우저 연동 스크립트
- [x] **Task 08**: 프론트엔드 데이터 통신 계층 (Tauri IPC 훅 & Zustand 스토어)
- [x] **Task 09**: 단일 TSX 퍼블리싱 모듈화 분해 및 Zustand 스토어 UI 바인딩
- [x] **Task 10**: 3사 지역 코드 매핑, LLM 기피어 추천, 스택 일괄입력 및 지원자수 정리

---

## 3. 단위 태스크 로드맵 요약 (총 10개 단위)

```text
[Phase 1: DB & 기반 인프라]
  Task 01: 프로젝트 뼈대 & 로깅/에러 인프라 세팅 (Tauri v2 + Axum)
  Task 02: SQLite DDL 생성 & CRUD 리포지토리

[Phase 2: 3사 실측 파싱 검증 & 크롤러 구축]
  Task 03: 3사 원본 응답 덤프 수집 & 파싱 규칙 확정 (Spike & Fixtures)
  Task 04: 사람인(GET), 잡코리아(POST), 인크루트(GET) 크롤러 모듈 완성

[Phase 3: 필터링 & 랭킹 엔진]
  Task 05: Rust 하드 룰 컷 & RRF 앙상블 랭킹 서비스
  Task 06: Gemini API 연동 LLM 다중 검색어 증강 모듈

[Phase 4: 연동 & 프론트엔드 데이터 바인딩]
  Task 07: Axum 로컬 세션 서버 & Tampermonkey 브라우저 연동 스크립트
  Task 08: 프론트엔드 데이터 통신 계층 (Tauri IPC 훅 & Zustand 스토어)
  Task 09: 단일 TSX 퍼블리싱 모듈화 분해 및 Zustand 스토어 UI 바인딩
```

---

## 4. 태스크별 상세 실행 명세

### 🔹 Task 01. 프로젝트 뼈대 & 로깅/에러 인프라 세팅
- **작업 목적**: Tauri v2 및 React 기본 프로젝트 뼈대를 구성하고, 계층별 디렉터리 분리 및 `x-trace-id` 기반 AOP/인터셉터 로깅 인프라 구축.
- **구현 대상**:
  - `src-tauri/Cargo.toml` 의존성(`tokio`, `tracing`, `rusqlite`, `serde`, `uuid` 등) 설정.
  - 계층 분리 디렉터리 스켈레톤 생성 (`controllers/`, `services/`, `repositories/`, `models/`, `helpers/`, `utils/`).
  - `utils/error_util.rs`: `[도메인]_[UX태그]_[상세원인]` 규격 에러 코드 빌더 구현.
  - `x-trace-id` 발급 및 `tracing-subscriber` 초기화.
- **완료 기준**: `cargo check` 통과 및 기본 로깅 포맷 출력 확인.

### 🔹 Task 02. SQLite DDL 생성 & CRUD 리포지토리 구축
- **작업 목적**: SQLite 3개 테이블(`job_profiles`, `job_postings`, `app_settings`) 스키마 자동 생성 및 원본 SQL/파라미터 로깅이 적용된 리포지토리 계층 완성.
- **구현 대상**:
  - `models/`: `JobProfile`, `JobPosting`, `AppSettings` DTO 구조체 정의.
  - `utils/db_initializer.rs`: 3개 테이블 DDL 및 인덱스 마이그레이션 실행기.
  - `repositories/`: 각 테이블별 기본 CRUD 함수 구현 (실행 직전 원본 SQL 전문 및 바인딩 파라미터 `DEBUG` 로깅 포함).
- **완료 기준**: `cargo test`를 통한 인메모리 SQLite 연결 및 테이블 생성, CRUD 쿼리 정상 동작 확인.

### 🔹 Task 03. 3사 원본 응답 덤프 수집 & 파싱 규칙 확정 (Spike & Fixtures)
- **작업 목적**: 3사(사람인, 잡코리아, 인크루트)의 실제 엔드포인트를 호출하여 원본 HTML/JSON 덤프 파일(`fixtures/`)을 수집하고 정확한 CSS 셀렉터와 파싱 필드를 사전 확정.
- **구현 대상**:
  - 임시 Fetch 스크립트 실행으로 3사 원본 응답 저장:
    - 사람인 GET 검색 결과 HTML (`fixtures/saramin_sample.html`)
    - 잡코리아 POST `_GI_List` 결과 HTML/JSON (`fixtures/jobkorea_sample.html`)
    - 인크루트 GET 검색 결과 HTML (`fixtures/incruit_sample.html`)
  - 공고 ID, 제목, 회사명, 마감일, 지원자 수, 근무지 추출 셀렉터 확정.
  - 잡코리아 `data-brazeinfo` 속성의 파이프(`|`) 분할 순서 및 인덱스 값 실측 매핑 확정.
- **완료 기준**: `fixtures/` 샘플 파일로부터 필드들이 결측치 없이 파싱되는 단위 파싱 함수 1회 통과.

### 🔹 Task 04. 3사 크롤러 모듈 완성 & 쿼리 조립 헬퍼
- **작업 목적**: Task 03에서 검증된 파싱 규칙을 바탕으로 사람인(GET), 잡코리아(POST), 인크루트(GET) 비동기 크롤러 및 쿼리 파라미터 빌더 완성.
- **구현 대상**:
  - `helpers/query_builder_helper.rs`: 다중 검색어와 고정 파라미터(서울/경기, 신입, 정규직) 결합 헬퍼.
  - `crawlers/saramin_crawler.rs`: 사람인 GET 검색 및 HTML 파서.
  - `crawlers/jobkorea_crawler.rs`: 잡코리아 POST `_GI_List` 호출 및 `data-brazeinfo` 파서.
  - `crawlers/incruit_crawler.rs`: 인크루트 GET 검색 및 HTML 파서.
- **완료 기준**: 3사 크롤러 모듈 호출 시 정형화된 공고 데이터 리스트 반환 확인 (`cargo test`).

### 🔹 Task 05. Rust 1차 하드 룰 컷 & RRF 앙상블 랭킹 서비스
- **작업 목적**: 수집된 공고로부터 블랙리스트 키워드를 초고속 제거하고, 다중 쿼리 순위를 RRF(k=60) 공식으로 결합하여 점수를 산출하는 서비스 구축.
- **구현 대상**:
  - `services/filter_service.rs`: 정규식 기반 기피 키워드(국비/부트캠프/파견 등) 및 경력 초과 필터링.
  - `services/ranking_service.rs`: `HashMap` 기반 RRF 수식(`1 / (60 + rank)`) 앙상블 점수 계산기.
  - `services/crawl_service.rs`: 크롤링 ➔ 필터 ➔ RRF 계산 ➔ DB Upsert 오케스트레이션.
- **완료 기준**: 더미 데이터 주입 시 블랙리스트 공고 제거율 및 RRF 순위 정렬, DB 적재 검증.

### 🔹 Task 06. Gemini API 연동 LLM 다중 검색어 증강 모듈
- **작업 목적**: 직무명과 기술 스택을 바탕으로 Gemini REST API를 호출하여 채용 검색용 3~5개 다중 검색어를 생성하는 모듈 구현.
- **구현 대상**:
  - `services/llm_service.rs`: Gemini API 비동기 통신 및 JSON 배열 응답 파싱.
  - `controllers/profile_controller.rs`: `generate_search_keywords` Tauri IPC 커맨드 연결.
- **완료 기준**: Mock 응답 또는 API 호출 테스트를 통한 키워드 배열 정상 반환 확인.

### 🔹 Task 07. Axum 로컬 세션 서버 & Tampermonkey 브라우저 연동
- **작업 목적**: 공고 지원 시 브라우저와 통신할 경량 로컬 서버(`http://localhost:3000`) 및 플랫폼별 DOM 감지/이력서 자동 선택 유저스크립트 구현.
- **구현 대상**:
  - `services/session_service.rs`: Active Job 인메모리 세션 관리.
  - `controllers/axum_api_controller.rs`: `GET /api/active-job`, `POST /api/applied` 라우팅.
  - `browser-scripts/job_assistant.user.js`: `MutationObserver` 기반 사람인/인크루트 바텀시트, 잡코리아 팝업 감지 및 이력서 선택/지원 완료 통지 로직.
- **완료 기준**: 로컬 API 호출 시 세션 상태 갱신 및 유저스크립트 정상 통신 확인.

### 🔹 Task 08. 프론트엔드 데이터 통신 계층 (순수 로직, 퍼블리싱 제외)
- **작업 목적**: 외부 퍼블리싱 산출물을 바로 결합할 수 있도록 Tauri IPC 통신 래퍼 및 Zustand 전역 상태 스토어 완성.
- **구현 대상**:
  - `src/types/`: 백엔드 DTO 매핑 인터페이스 격리 정의.
  - `src/services/tauri-client.ts`: `x-trace-id` 주입 및 입출력 콘솔 로깅이 적용된 `loggedInvoke` IPC 인터셉터.
  - `src/store/`: 공고 리스트, 프로필, 필터 상태 관리 Zustand 스토어.
  - `src/hooks/`: `useJobPostings`, `useJobProfiles`, `useTauriEvent` 커스텀 훅.
- **완료 기준**: `pnpm build` 통과 및 IPC 더미 호출 정상 바인딩 확인 (UI 마크업 없음).

### 🔹 Task 09. 단일 TSX 퍼블리싱 모듈화 분해 및 Zustand 스토어 UI 바인딩 ⭐️ [신규]
- **작업 목적**: 단일 파일로 전달된 모놀리식 `.tsx` 퍼블리싱 마크업을 단일 책임 원칙(SRP)에 따라 도메인별 리액트 컴포넌트로 분해하고, Task 08에서 구축된 Zustand 스토어 및 커스텀 훅과 실제 데이터 바인딩을 완료함.
- **구현 대상**:
  - **컴포넌트 분해 (`src/components/`)**:
    - `layout/Header.tsx`: 상단 로고, 프로필별 직무 탭(카운트 뱃지), 플랫폼 필터 토글 칩, 정렬 드롭다운, [수집 시작/새로고침] 버튼, 설정 버튼.
    - `jobs/JobCard.tsx` & `JobAccordion.tsx`: 접힘 뷰(RRF 매칭 점수 뱃지, 회사명, 제목, 재택 칩, 지원자 수, [공고 열기 & 지원], [패스]) 및 펼침 뷰(본문 요건 요약, 매핑 이력서 변경 드롭다운, 포트폴리오 링크 복사).
    - `settings/SettingsDrawer.tsx`: 우측 슬라이드 드로어 (직무 프로필 등록, LLM 다중 검색어 태그 칩 및 `[AI 검색어 추천]` 연동, Gemini API Key 마스킹 입력 및 연결 테스트, 블랙리스트 관리).
  - **상태 및 이벤트 바인딩**:
    - 하드코딩된 mock/더미 배열을 전면 제거하고 `useJobStore`, `useProfileStore`, `useSettingsStore` 실제 상태로 교체.
    - `job-status-changed` 수신 시 해당 공고 카드가 즉시 `[지원 완료 ✔]`(반투명) 상태로 전환되는 시각 렌더링 검증.
    - 로딩(Loading Skeleton), 빈 목록(Empty), 통신 에러(Error Toast) 처리.
- **완료 기준**: `pnpm build` 및 `pnpm lint` 통과, 컴포넌트별 계층 분리 무결성, 실제 백엔드 데이터와의 렌더링 정상 연동 확인.

- [x] Task 11: Tauri 인앱 웹뷰(In-App Webview) 전환 및 30일 세션 연장·소셜 자동 재인증 통합
- [x] Task 12: 시스템 설정 내 소셜(카카오/네이버) 사전 세션 연동 및 인앱 웹뷰 인증 파이프라인 구축
- [x] Task 13: 통합 경력 조건 필터(최소·최대 드롭다운) 및 크롤러 쿼리 매퍼 구현
- [x] Task 14: 비개발자·범용 구직자 확장 기능 구현

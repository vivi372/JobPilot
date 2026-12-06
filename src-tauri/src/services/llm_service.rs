//! Google Gemini REST API 연동 LLM 다중 검색어 증강 서비스 모듈.
//!
//! - 목적: 직무명과 주력 기술 스택을 기반으로 한국 채용 포털(사람인·잡코리아·인크루트) 검색 적중률을 높이는 3~5개의 검색 키워드를 생성합니다.

use std::collections::HashSet;
use std::time::Duration;

use crate::models::{
    GeminiContent, GeminiErrorResponse, GeminiGenerationConfig, GeminiPart, GeminiRequest,
    GeminiResponse, GenerateKeywordsRequest, QueryExpansionResponse,
};
use crate::repositories::{DbPool, SettingsRepository};
use crate::utils::error_util::{build_error_code, AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// Gemini API 기본 엔드포인트 베이스 URL.
const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
/// 기본으로 사용하는 Google Gemini 모델 식별자.
const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";
/// Gemini API HTTP 요청 기본 타임아웃(15초).
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// 증강 키워드 최소 보장 개수.
const MIN_KEYWORDS_COUNT: usize = 3;
/// 증강 키워드 최대 허용 개수.
const MAX_KEYWORDS_COUNT: usize = 5;

/// Gemini LLM 서비스의 엔드포인트, 모델, 요청 타임아웃 설정 구조체.
///
/// - 목적: 운영 환경 기본값과 테스트용 로컬 목 서버 설정을 일관된 구조체로 주입받습니다.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 06 M3 컨트롤러 연결 전 바이너리 크레이트 미참조 경로 허용
pub struct LlmConfig {
    /// Gemini REST API 기본 베이스 URL (예: `"https://generativelanguage.googleapis.com"`).
    pub base_url: String,
    /// 호출할 Gemini 모델 이름 (예: `"gemini-3.5-flash-lite"`).
    pub model: String,
    /// HTTP 요청 전체 타임아웃 시간.
    pub request_timeout: Duration,
}

impl Default for LlmConfig {
    /// 운영 환경 표준 Gemini API 설정 기본값을 생성합니다.
    ///
    /// - 목적: 별도 설정 없이도 `gemini-3.5-flash-lite` 모델과 15초 타임아웃으로 즉시 초기화할 수 있도록 합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 기본값이 채워진 `LlmConfig`
    /// - 에러: 없음
    fn default() -> Self {
        Self {
            base_url: DEFAULT_GEMINI_BASE_URL.to_string(),
            model: DEFAULT_GEMINI_MODEL.to_string(),
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        }
    }
}

/// Google Gemini REST API 호출 및 검색어 증강 파이프라인을 담당하는 서비스.
///
/// - 목적: 단일 재사용 `reqwest::Client`를 보관하며 API 키 조회, 프롬프트 구성, HTTP 호출, 마크다운 백틱 방어 파싱, 3~5개 정규화 및 안전 폴백을 수행합니다.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 06 M3 컨트롤러 연결 전 바이너리 크레이트 미참조 경로 허용
pub struct LlmService {
    /// 연결 풀링을 위해 서비스 생명주기 동안 단일 인스턴스로 재사용하는 비동기 HTTP 클라이언트.
    client: reqwest::Client,
    /// Gemini API 베이스 URL, 모델 및 타임아웃 설정.
    config: LlmConfig,
}

#[allow(dead_code)] // Task 06 M3 컨트롤러 및 main.rs 연결 전 바이너리 크레이트 미참조 경로 허용
/// Gemini `generateContent` 원시 응답 본문에서 마크다운 코드블록을 제거하고 `Vec<String>` 배열을 추출합니다.
#[allow(clippy::result_large_err)]
fn parse_gemini_string_array(body_text: &str, trace_id: &str) -> Result<Vec<String>, AppError> {
    let gemini_response: GeminiResponse = serde_json::from_str(body_text).map_err(|err| {
        parse_failed_error(
            format!("Gemini API 응답 JSON 역직렬화에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    if let Some(api_error) = gemini_response.error {
        return Err(map_gemini_error_payload(&api_error, trace_id));
    }

    let raw_candidate_text = extract_candidate_text(&gemini_response).ok_or_else(|| {
        parse_failed_error(
            "Gemini API 응답에 유효한 후보 텍스트(candidates.content.parts)가 없습니다.",
            trace_id,
        )
    })?;

    let stripped_json = strip_markdown_code_fence(&raw_candidate_text);
    serde_json::from_str(stripped_json).map_err(|err| {
        parse_failed_error(
            format!("Gemini 응답 텍스트를 문자열 배열(Vec<String>)로 파싱하지 못했습니다: {err}"),
            trace_id,
        )
    })
}

impl LlmService {
    /// 기본 운영 설정(`LlmConfig::default()`)으로 `LlmService`를 초기화합니다.
    ///
    /// - 목적: 애플리케이션 부팅 시 단일 `reqwest::Client`를 생성해 서비스 상태로 등록합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `LlmService` 인스턴스
    /// - 에러: HTTP 클라이언트 빌더 초기화 실패 시 `LLM_ERROR_NETWORK`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    pub fn new() -> Result<Self, AppError> {
        Self::with_config(LlmConfig::default())
    }

    /// 지정된 베이스 URL로 `LlmService`를 초기화합니다.
    ///
    /// - 목적: 오프라인 단위·통합 테스트에서 로컬 Axum 목 서버 주소(`http://127.0.0.1:{port}`)를 손쉽게 연결합니다.
    /// - 입력/인자: `base_url` - 대체할 Gemini API 베이스 URL
    /// - 반환값: 지정된 `base_url`이 적용된 `LlmService`
    /// - 에러: HTTP 클라이언트 빌더 초기화 실패 시 `LLM_ERROR_NETWORK`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    pub fn with_base_url(base_url: impl Into<String>) -> Result<Self, AppError> {
        let config = LlmConfig {
            base_url: base_url.into(),
            ..LlmConfig::default()
        };
        Self::with_config(config)
    }

    /// 사용자 지정 `LlmConfig`로 `LlmService`를 초기화합니다.
    ///
    /// - 목적: 커스텀 모델명·타임아웃(예: 타임아웃 테스트) 및 루프백 호스트 `.no_proxy()` 자동 비활성화를 지원합니다.
    /// - 입력/인자: `config` - 적용할 `LlmConfig`
    /// - 반환값: 지정된 설정으로 초기화된 `LlmService`
    /// - 에러: HTTP 클라이언트 빌더 초기화 실패 시 `LLM_ERROR_NETWORK`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    pub fn with_config(config: LlmConfig) -> Result<Self, AppError> {
        let mut client_builder = reqwest::Client::builder().timeout(config.request_timeout);

        // 테스트 환경에서 시스템 HTTP 프록시 변수가 로컬 목 서버(127.0.0.1, localhost, ::1) 요청을 가로채지 않도록 우회합니다.
        if is_loopback_url(&config.base_url) {
            client_builder = client_builder.no_proxy();
        }

        let client = client_builder.build().map_err(|err| {
            let sanitized_err = err.without_url();
            AppError::Structured(AppErrorResponse::new(
                AppDomain::Llm,
                UxTag::Error,
                "NETWORK",
                format!("Gemini HTTP 클라이언트 초기화에 실패했습니다: {sanitized_err}"),
                trace_util::generate_trace_id(),
            ))
        })?;

        Ok(Self { client, config })
    }

    /// 사용자 직무명과 기술 스택을 기반으로 Gemini `generateContent` 요청 페이로드(`GeminiRequest`)를 조립합니다.
    ///
    /// - 목적: 한국 채용 포털 최적화 시스템 지침, 사용자 프롬프트, `application/json` 응답 강제 설정(`temperature = 0.3`)을 표준 DTO로 생성합니다.
    /// - 입력/인자: `request` - 직무명(`profile_name`)과 기술 스택(`tech_tags`)이 담긴 요청 DTO
    /// - 반환값: 직렬화 가능한 `GeminiRequest`
    /// - 에러: 없음
    pub fn build_gemini_request(&self, request: &GenerateKeywordsRequest) -> GeminiRequest {
        let profile_name = request.profile_name.trim();

        let prompt_text = format!(
            "You are an expert tech recruiter and job search assistant for Korean job portals (Saramin, JobKorea, Incruit).\n\
Given a candidate's target job title, generate 3 to 5 highly relevant search queries that recruiters and companies in Korea actually use in job postings.\n\
\n\
Rules:\n\
1. Return ONLY a valid JSON array of 3 to 5 strings (e.g. [\"풀스택 개발자\", \"풀스택\", \"Fullstack\", \"웹 개발자\"]).\n\
2. Combine Korean job title variations and English job title terms.\n\
3. Do not over-specialize to narrow tech-stack-only queries; keep each keyword concise (1-3 words) and centered on the job title.\n\
4. Do not include markdown formatting (like ```json), commentary, or extra text.\n\
\n\
Target Job Title: {profile_name}"
        );

        GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart { text: prompt_text }],
            }],
            generation_config: Some(GeminiGenerationConfig {
                response_mime_type: "application/json".to_string(),
                temperature: Some(0.3),
            }),
        }
    }

    /// SQLite에서 Gemini API 키를 로드해 다중 검색 키워드(3~5개)를 증강 생성합니다.
    ///
    /// - 목적:
    ///   1. 입력 `profile_name` 공백 검증(`PROFILE_FIELD_EMPTY_NAME`)
    ///   2. `SettingsRepository::get_settings`를 통한 API 키 조회 및 미설정 시 패닉/HTTP 호출 없는 폴백 키워드 반환(`LLM_WARN_API_KEY_MISSING`)
    ///   3. 단일 `reqwest::Client`로 Gemini API 호출 및 민감 URL(`?key=...`) 노출 차단(`err.without_url()`)
    ///   4. 마크다운 코드블록(```` ```json ... ``` ````) 제거 파싱, 대소문자 무시 중복 제거, `3..=5`개 수량 보정
    /// - 입력/인자:
    ///   - `&self` - `LlmService` 참조
    ///   - `db_pool` - `app_settings` 조회용 공유 SQLite 연결 풀
    ///   - `request` - 직무명 및 기술 스택 요청 DTO
    ///   - `trace_id` - 분산 추적 식별자(공백 시 UUID v4 자동 발급)
    /// - 반환값: 정제·중복 제거·수량 보정(3~5개)된 검색 키워드 `Vec<String>`
    /// - 에러:
    ///   - 직무명 공백 시 `PROFILE_FIELD_EMPTY_NAME`
    ///   - DB 조회 실패 시 `DB_*`
    ///   - 인증 실패(401/403) 시 `LLM_WARN_UNAUTHORIZED`
    ///   - 한도 초과(429) 시 `LLM_WARN_RATE_LIMIT`
    ///   - 네트워크·타임아웃·기타 비정상 상태 코드 시 `LLM_ERROR_NETWORK`
    ///   - 응답 JSON 또는 문자열 배열 파싱 실패 시 `LLM_WARN_PARSE_FAILED`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(self, db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub async fn generate_search_keywords(
        &self,
        db_pool: &DbPool,
        request: &GenerateKeywordsRequest,
        trace_id: &str,
    ) -> Result<Vec<String>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        // 1단계: 직무명 공백 검증 (빈 직무명은 LLM 호출 전 즉시 FIELD 에러로 차단)
        let trimmed_profile_name = request.profile_name.trim();
        if trimmed_profile_name.is_empty() {
            return Err(AppError::Structured(AppErrorResponse::new(
                AppDomain::Profile,
                UxTag::Field,
                "EMPTY_NAME",
                "직무 프로필 이름은 비어 있을 수 없습니다.",
                &resolved_trace_id,
            )));
        }

        // 2단계: SettingsRepository를 통해 전역 설정에서 Gemini API 키 조회
        let settings = SettingsRepository::get_settings(db_pool, &resolved_trace_id)?;
        let api_key = match settings
            .gemini_api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            Some(key) => key.to_string(),
            None => {
                // API 키 미등록 시 패닉이나 HTTP 요청 없이 WARN 로그를 남기고 결정적 폴백 키워드를 반환합니다.
                let warn_code = build_error_code(AppDomain::Llm, UxTag::Warn, "API_KEY_MISSING");
                tracing::warn!(
                    code = %warn_code,
                    trace_id = %resolved_trace_id,
                    "Gemini API 키가 설정되지 않아 기본 폴백 검색어(3~5개)를 생성합니다."
                );
                return Ok(build_fallback_keywords(
                    trimmed_profile_name,
                    &request.tech_tags,
                ));
            }
        };

        // 3단계: GeminiRequest 조립 및 단일 HTTP 클라이언트로 비동기 POST 요청 전송
        let gemini_request = self.build_gemini_request(request);
        let endpoint_url = self.build_endpoint_url();

        // 보안 주의: api_key 및 ?key=... 쿼리가 포함된 전체 URL은 절대 로그나 에러 메시지에 기록하지 않습니다.
        let body_text = self
            .send_generate_content_request(&endpoint_url, &api_key, &gemini_request, &resolved_trace_id)
            .await?;

        // 4단계: GeminiResponse 역직렬화, API 오류 객체 매핑, 마크다운 코드블록 방어 및 Vec<String> 파싱
        let parsed_keywords = parse_gemini_string_array(&body_text, &resolved_trace_id)?;

        // 5단계: 공백 제거, 대소문자 무시 중복 제거, 3개 미만 보충 및 5개 초과 절단
        Ok(normalize_and_bound_keywords(
            parsed_keywords,
            trimmed_profile_name,
            &request.tech_tags,
        ))
    }

    /// 등록된 직무 프로필 이름을 기반으로 Gemini LLM에게 채용 공고 기피 키워드(5~7개) 추천을 요청합니다.
    ///
    /// - 목적: 학원 수강생 모집(국비/부트캠프), 단순 노무/데이터 라벨링, 파견/상주, 단순 OP 성격의 지뢰 공고 필터용 키워드를 추천합니다.
    /// - 입력/인자: `db_pool` - API 키 조회용 DB 풀, `profile_names` - 사용자 직무 프로필명 슬라이스, `trace_id` - 분산 추적 식별자
    /// - 반환값: 중복 제거 및 정제된 기피 키워드 목록(`Vec<String>`, 최대 7개)
    /// - 에러: DB/네트워크/인증/한도/파싱 실패 시 표준 `AppError` 반환 (API 키 미설정 시 기본 폴백 키워드 반환)
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self, db_pool), ret, err)]
    pub async fn recommend_blacklist_keywords(
        &self,
        db_pool: &DbPool,
        profile_names: &[String],
        trace_id: &str,
    ) -> Result<Vec<String>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let cleaned_names: Vec<String> = profile_names
            .iter()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        let joined_profiles = if cleaned_names.is_empty() {
            "소프트웨어 개발자".to_string()
        } else {
            cleaned_names.join(", ")
        };

        let settings = SettingsRepository::get_settings(db_pool, &resolved_trace_id)?;
        let api_key = match settings
            .gemini_api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            Some(key) => key.to_string(),
            None => {
                let warn_code = build_error_code(AppDomain::Llm, UxTag::Warn, "API_KEY_MISSING");
                tracing::warn!(
                    code = %warn_code,
                    trace_id = %resolved_trace_id,
                    "Gemini API 키가 미설정되어 기본 기피 키워드 추천 목록으로 폴백합니다."
                );
                return Ok(vec![
                    "국비".to_string(),
                    "부트캠프".to_string(),
                    "데이터라벨링".to_string(),
                    "파견".to_string(),
                    "상주".to_string(),
                    "전산OP".to_string(),
                ]);
            }
        };

        let prompt_text = format!(
            "사용자의 목표 직무는 다음과 같다: [{joined_profiles}]. \
이 직무의 주니어/개발자가 채용 사이트에서 걸러야 할 학원 수강생 모집(국비/부트캠프), 단순 노무/데이터 라벨링, 파견/상주, 단순 OP 성격의 공고 제목/본문 기피 키워드 5~7개를 추천하라. \
응답은 오직 JSON 문자열 배열 형태([\"단순유지보수\", \"전산OP\", ...])로만 출력하라."
        );

        let gemini_request = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart { text: prompt_text }],
            }],
            generation_config: Some(GeminiGenerationConfig {
                response_mime_type: "application/json".to_string(),
                temperature: Some(0.3),
            }),
        };

        let endpoint_url = self.build_endpoint_url();
        let response_body = self
            .send_generate_content_request(
                &endpoint_url,
                &api_key,
                &gemini_request,
                &resolved_trace_id,
            )
            .await?;

        let raw_keywords = parse_gemini_string_array(&response_body, &resolved_trace_id)?;
        let mut seen = HashSet::new();
        let mut deduped = Vec::new();
        for kw in raw_keywords {
            let trimmed = kw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen.insert(trimmed.to_lowercase()) {
                deduped.push(trimmed.to_string());
            }
            if deduped.len() >= 7 {
                break;
            }
        }

        Ok(deduped)
    }

    /// 직무명 저장 시 기술스택 필요 여부(`requires_tech_stack`)와 직무 맞춤 기피어(`recommended_blacklists`)를 분석·반환합니다.
    ///
    /// - 목적: 개발/인프라/데이터/UI·UX 디자인 등 특정 툴·스택 지식이 필수인 직무는 `requires_tech_stack = true`,
    ///   마케팅/영업/경영지원/기획/회계 등 일반 직무는 `false`로 판별하고 직무 특성에 맞는 기피어(5~7개)를 제안합니다.
    /// - 에러 방어: Gemini API 키 미설정 또는 호출 실패 시에도 프로필 저장 흐름이 끊기지 않도록 결정적 휴리스틱 폴백 결과를 반환합니다.
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self, db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub async fn expand_job_profile(
        &self,
        db_pool: &DbPool,
        job_title: &str,
        global_skills: &[String],
        trace_id: &str,
    ) -> Result<QueryExpansionResponse, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let trimmed_title = job_title.trim();
        if trimmed_title.is_empty() {
            return Err(AppError::Structured(AppErrorResponse::new(
                AppDomain::Profile,
                UxTag::Field,
                "EMPTY_NAME",
                "직무 프로필 이름은 비어 있을 수 없습니다.",
                &resolved_trace_id,
            )));
        }

        let settings = SettingsRepository::get_settings(db_pool, &resolved_trace_id)?;
        let api_key = match settings
            .gemini_api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            Some(key) => key.to_string(),
            None => {
                tracing::warn!(
                    trace_id = %resolved_trace_id,
                    job_title = %trimmed_title,
                    "Gemini API 키가 설정되지 않아 휴리스틱 기반 직무 분석 폴백을 반환합니다."
                );
                return Ok(build_fallback_expansion(trimmed_title, global_skills));
            }
        };

        let skills_str = if global_skills.is_empty() {
            "없음".to_string()
        } else {
            global_skills.join(", ")
        };
        let prompt_text = format!(
            "당신은 한국 채용 시장(사람인, 잡코리아) 전문 커리어 컨설턴트입니다.\n\
             아래 직무명과 전역 보유 역량을 분석하여 반드시 순수 JSON 객체 하나만 출력하세요.\n\n\
             [판별 기준]\n\
             - 소프트웨어 개발, 인프라, 데이터 분석, AI/ML, 보안, QA, UI/UX 디자인, 퍼블리싱 등 특정 툴/기술 스택 지식이 필수적인 직무 -> requires_tech_stack: true\n\
             - 마케팅, 영업, 경영지원/총무, 인사, 기획, 회계, CS 등 툴 지식보다 업무 경험 및 자격 조건이 중심인 일반 직무 -> requires_tech_stack: false\n\n\
             [입력]\n\
             - 직무명: {trimmed_title}\n\
             - 전역 보유 스택/툴: {skills_str}\n\n\
             [출력 JSON 스키마]\n\
             {{\n\
               \"job_title\": \"{trimmed_title}\",\n\
               \"queries\": [\"검색어1\", \"검색어2\", \"검색어3\"],\n\
               \"requires_tech_stack\": true,\n\
               \"recommended_blacklists\": [\"기피어1\", \"기피어2\", \"기피어3\", \"기피어4\", \"기피어5\"],\n\
               \"reason\": \"한 줄 판별 사유\"\n\
             }}"
        );

        let gemini_request = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart { text: prompt_text }],
            }],
            generation_config: Some(GeminiGenerationConfig {
                response_mime_type: "application/json".to_string(),
                temperature: Some(0.2),
            }),
        };

        let endpoint_url = self.build_endpoint_url();
        match self
            .send_generate_content_request(&endpoint_url, &api_key, &gemini_request, &resolved_trace_id)
            .await
        {
            Ok(body_text) => match parse_query_expansion_response(&body_text, trimmed_title, &resolved_trace_id) {
                Ok(parsed) => Ok(parsed),
                Err(err) => {
                    tracing::warn!(
                        trace_id = %resolved_trace_id,
                        error = %err,
                        "Gemini 직무 분석 JSON 파싱 실패로 휴리스틱 폴백을 사용합니다."
                    );
                    Ok(build_fallback_expansion(trimmed_title, global_skills))
                }
            },
            Err(err) => {
                tracing::warn!(
                    trace_id = %resolved_trace_id,
                    error = %err,
                    "Gemini 직무 분석 호출 실패로 휴리스틱 폴백을 사용합니다."
                );
                Ok(build_fallback_expansion(trimmed_title, global_skills))
            }
        }
    }

    /// 설정된 `base_url`과 `model`을 조합해 쿼리 시크릿이 없는 Gemini `generateContent` 엔드포인트 URL을 생성합니다.
    ///
    /// - 목적: 로깅 및 요청 URL 구성 시 `base_url` 끝 슬래시 유무와 무관하게 일관된 경로를 만듭니다.
    /// - 입력/인자: `&self` - `LlmService` 참조
    /// - 반환값: `{base_url}/v1beta/models/{model}:generateContent` 형식의 URL 문자열
    /// - 에러: 없음
    fn build_endpoint_url(&self) -> String {
        let base = self.config.base_url.trim().trim_end_matches('/');
        let model = self.config.model.trim();
        format!("{base}/v1beta/models/{model}:generateContent")
    }

    /// 단일 `reqwest::Client`를 사용해 Gemini `generateContent` 엔드포인트로 POST 요청을 전송하고 원시 응답 본문을 반환합니다.
    ///
    /// - 목적: 네트워크 오류 시 `reqwest::Error::without_url()`로 `?key=` 시크릿을 제거한 뒤 표준 에러 코드로 매핑합니다.
    /// - 입력/인자:
    ///   - `&self` - `LlmService` 참조
    ///   - `endpoint_url` - 시크릿 쿼리가 제외된 엔드포인트 URL
    ///   - `api_key` - `query` 파라미터로만 전달되는 Gemini API 키(절대 로깅 금지)
    ///   - `gemini_request` - 직렬화할 `GeminiRequest` 페이로드
    ///   - `trace_id` - 정규화된 분산 추적 식별자
    /// - 반환값: HTTP 2xx 응답 본문 문자열
    /// - 에러:
    ///   - 401/403 수신 시 `LLM_WARN_UNAUTHORIZED`
    ///   - 429 수신 시 `LLM_WARN_RATE_LIMIT`
    ///   - 연결·타임아웃·기타 비정상 상태 코드 시 `LLM_ERROR_NETWORK`
    #[allow(clippy::result_large_err)]
    async fn send_generate_content_request(
        &self,
        endpoint_url: &str,
        api_key: &str,
        gemini_request: &GeminiRequest,
        trace_id: &str,
    ) -> Result<String, AppError> {
        let response = self
            .client
            .post(endpoint_url)
            .query(&[("key", api_key)])
            .json(gemini_request)
            .send()
            .await
            .map_err(|err| {
                // reqwest::Error Display 문자열에는 ?key=... 전체 URL이 포함될 수 있으므로 반드시 without_url()로 제거합니다.
                let sanitized_err = err.without_url();
                tracing::error!(
                    trace_id = %trace_id,
                    endpoint = %endpoint_url,
                    error = %sanitized_err,
                    "Gemini API HTTP 요청 전송 실패"
                );
                AppError::Structured(AppErrorResponse::new(
                    AppDomain::Llm,
                    UxTag::Error,
                    "NETWORK",
                    format!("Gemini API 서버 연결에 실패했습니다: {sanitized_err}"),
                    trace_id,
                ))
            })?;

        let status = response.status();
        if !status.is_success() {
            return Err(map_http_status_error(status, trace_id));
        }

        response.text().await.map_err(|err| {
            let sanitized_err = err.without_url();
            tracing::error!(
                trace_id = %trace_id,
                endpoint = %endpoint_url,
                error = %sanitized_err,
                "Gemini API 응답 본문 수신 실패"
            );
            AppError::Structured(AppErrorResponse::new(
                AppDomain::Llm,
                UxTag::Error,
                "NETWORK",
                format!("Gemini API 응답 본문 수신 중 오류가 발생했습니다: {sanitized_err}"),
                trace_id,
            ))
        })
    }
}

/// 대상 URL이 로컬 루프백 호스트(`127.0.0.1`, `localhost`, `::1`, `[::1]`)를 가리키는지 판별합니다.
///
/// - 목적: 테스트 환경에 시스템 프록시 환경 변수가 설정되어 있어도 로컬 Axum 목 서버 요청이 프록시로 우회되지 않도록 `.no_proxy()`를 적용합니다.
/// - 입력/인자: `raw_url` - 검사할 기준 URL 문자열
/// - 반환값: 루프백 호스트이면 `true`, 그렇지 않으면 `false`
/// - 에러: 없음
fn is_loopback_url(raw_url: &str) -> bool {
    reqwest::Url::parse(raw_url.trim())
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
        .is_some_and(|host| matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

/// 비정상 HTTP 상태 코드를 표준 `LLM_*` 에러 응답으로 변환합니다.
///
/// - 목적: 401/403 인증 오류, 429 사용량 초과, 그 외 HTTP 오류를 규격화된 UX 태그와 에러 코드로 매핑합니다.
/// - 입력/인자: `status` - HTTP 응답 상태 코드, `trace_id` - 정규화된 분산 추적 식별자
/// - 반환값: 매핑된 `AppError::Structured`
/// - 에러: 없음
fn map_http_status_error(status: reqwest::StatusCode, trace_id: &str) -> AppError {
    match status.as_u16() {
        401 | 403 => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "UNAUTHORIZED",
            format!(
                "Gemini API 키 인증에 실패했습니다 (HTTP {}). 설정에서 API 키를 확인해 주세요.",
                status.as_u16()
            ),
            trace_id,
        )),
        429 => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "RATE_LIMIT",
            "Gemini API 요청 한도를 초과했습니다 (HTTP 429). 잠시 후 다시 시도해 주세요.",
            trace_id,
        )),
        _ => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Error,
            "NETWORK",
            format!(
                "Gemini API 요청이 비정상 상태 코드(HTTP {})를 반환했습니다.",
                status.as_u16()
            ),
            trace_id,
        )),
    }
}

/// `GeminiResponse.error` 본문 객체를 표준 `LLM_*` 에러 응답으로 변환합니다.
///
/// - 목적: HTTP 200 또는 비-2xx 본문에 포함된 Google API 오류 코드(`401`, `403`, `429` 등)를 일관되게 매핑합니다.
/// - 입력/인자: `api_error` - Gemini API 오류 객체 참조, `trace_id` - 정규화된 분산 추적 식별자
/// - 반환값: 매핑된 `AppError::Structured`
/// - 에러: 없음
fn map_gemini_error_payload(api_error: &GeminiErrorResponse, trace_id: &str) -> AppError {
    match api_error.code {
        401 | 403 => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "UNAUTHORIZED",
            format!(
                "Gemini API 키 인증에 실패했습니다 ({}: {}).",
                api_error.status, api_error.message
            ),
            trace_id,
        )),
        429 => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "RATE_LIMIT",
            format!(
                "Gemini API 요청 한도를 초과했습니다 ({}: {}).",
                api_error.status, api_error.message
            ),
            trace_id,
        )),
        _ => AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Error,
            "NETWORK",
            format!(
                "Gemini API가 오류를 반환했습니다 (code={}, {}: {}).",
                api_error.code, api_error.status, api_error.message
            ),
            trace_id,
        )),
    }
}

/// `LLM_WARN_PARSE_FAILED` 표준 파싱 실패 에러를 생성합니다.
///
/// - 목적: 응답 JSON 불량, 후보 부재, 문자열 배열 파싱 실패 분기에서 동일한 코드 생성을 재사용합니다.
/// - 입력/인자: `message` - 사용자 및 로그용 상세 안내 메시지, `trace_id` - 정규화된 분산 추적 식별자
/// - 반환값: `AppError::Structured(LLM_WARN_PARSE_FAILED)`
/// - 에러: 없음
fn parse_failed_error(message: impl Into<String>, trace_id: &str) -> AppError {
    AppError::Structured(AppErrorResponse::new(
        AppDomain::Llm,
        UxTag::Warn,
        "PARSE_FAILED",
        message,
        trace_id,
    ))
}

/// `GeminiResponse`의 첫 번째 후보에서 비어 있지 않은 응답 텍스트를 추출합니다.
///
/// - 목적: `candidates[0].content.parts`의 텍스트 파트를 안전하게 이어 붙여 파싱 대상 원문 문자열을 확보합니다.
/// - 입력/인자: `response` - 역직렬화된 `GeminiResponse` 참조
/// - 반환값: 비어 있지 않은 텍스트가 있으면 `Some(String)`, 후보 또는 텍스트가 없으면 `None`
/// - 에러: 없음
fn extract_candidate_text(response: &GeminiResponse) -> Option<String> {
    let candidate = response.candidates.as_deref()?.first()?;
    let combined: String = candidate
        .content
        .parts
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join("");

    if combined.trim().is_empty() {
        None
    } else {
        Some(combined)
    }
}

/// 모델 응답 텍스트 앞뒤에 붙을 수 있는 마크다운 코드블록 펜스(```` ```json ````, ```` ``` ````)를 제거합니다.
///
/// - 목적: `response_mime_type = "application/json"` 설정에도 불구하고 모델이 코드블록을 감싸 반환하는 경우 JSON 파싱 실패를 방지합니다.
/// - 입력/인자: `raw` - 모델이 반환한 원시 텍스트 슬라이스
/// - 반환값: 앞뒤 코드블록과 여백이 제거된 순수 JSON 후보 문자열 슬라이스
/// - 에러: 없음
fn strip_markdown_code_fence(raw: &str) -> &str {
    let mut cleaned = raw.trim();

    if let Some(after_open) = cleaned.strip_prefix("```") {
        let after_open = after_open.trim_start();
        // 여는 ``` 바로 뒤에 오는 대소문자 무관 "json" 언어 태그(뒤에 공백·'['·문자열 끝이 오는 경우)를 안전하게 제거합니다.
        let after_lang = if after_open
            .get(..4)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("json"))
        {
            let rest = &after_open[4..];
            if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('[') {
                rest.trim_start()
            } else {
                after_open
            }
        } else {
            after_open
        };
        cleaned = after_lang;
    }

    if let Some(before_close) = cleaned.strip_suffix("```") {
        cleaned = before_close.trim();
    }

    cleaned.trim()
}

/// 대소문자를 무시한 중복 여부를 판별하며 후보 키워드를 목록에 추가합니다.
///
/// - 목적: `"Rust"`와 `"rust"`, `"Backend"`와 `"backend"` 등 대소문자만 다른 중복 키워드가 누적되지 않도록 차단합니다.
/// - 입력/인자: `keywords` - 누적 키워드 벡터, `seen_lower` - 소문자 기준 이미 등록된 키워드 집합, `candidate` - 추가할 원본 키워드 후보
/// - 반환값: 신규로 추가되었으면 `true`, 공백이거나 중복이면 `false`
/// - 에러: 없음
fn push_unique_keyword(
    keywords: &mut Vec<String>,
    seen_lower: &mut HashSet<String>,
    candidate: &str,
) -> bool {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lowered = trimmed.to_lowercase();
    if seen_lower.insert(lowered) {
        keywords.push(trimmed.to_string());
        true
    } else {
        false
    }
}

/// 파싱된 키워드 목록을 정제·중복 제거한 뒤 `3..=5`개 범위로 보정합니다.
///
/// - 목적: 빈 문자열 제거, 대소문자 무시 중복 제거, 3개 미만 시 직무명·기술 스택·접미사 폴백 보충, 5개 초과 시 상한 절단을 보장합니다.
/// - 입력/인자: `raw_keywords` - LLM 또는 폴백에서 생성된 원본 키워드 벡터, `profile_name` - 공백 제거된 직무명, `tech_tags` - 사용자 주력 기술 스택 슬라이스
/// - 반환값: 항상 3~5개의 비어 있지 않은 고유 키워드가 담긴 `Vec<String>`
/// - 에러: 없음
fn normalize_and_bound_keywords(
    raw_keywords: Vec<String>,
    profile_name: &str,
    tech_tags: &[String],
) -> Vec<String> {
    let trimmed_profile = profile_name.trim();
    let mut seen_lower = HashSet::new();
    let mut normalized = Vec::new();

    for raw in raw_keywords {
        push_unique_keyword(&mut normalized, &mut seen_lower, &raw);
    }

    // 3개 미만인 경우 직무명, 기술 스택, 조합어, 표준 접미사 순으로 결정적 보충을 수행합니다.
    if normalized.len() < MIN_KEYWORDS_COUNT {
        let _ = push_unique_keyword(&mut normalized, &mut seen_lower, trimmed_profile);
    }

    if normalized.len() < MIN_KEYWORDS_COUNT {
        for tag in tech_tags {
            if push_unique_keyword(&mut normalized, &mut seen_lower, tag)
                && normalized.len() >= MIN_KEYWORDS_COUNT
            {
                break;
            }
        }
    }

    if normalized.len() < MIN_KEYWORDS_COUNT {
        for tag in tech_tags {
            let trimmed_tag = tag.trim();
            if trimmed_tag.is_empty() {
                continue;
            }
            let combined = format!("{trimmed_tag} {trimmed_profile}");
            if push_unique_keyword(&mut normalized, &mut seen_lower, &combined)
                && normalized.len() >= MIN_KEYWORDS_COUNT
            {
                break;
            }
        }
    }

    if normalized.len() < MIN_KEYWORDS_COUNT {
        for suffix in ["개발자", "엔지니어", "채용"] {
            let candidate = format!("{trimmed_profile} {suffix}");
            if push_unique_keyword(&mut normalized, &mut seen_lower, &candidate)
                && normalized.len() >= MIN_KEYWORDS_COUNT
            {
                break;
            }
        }
    }

    if normalized.len() > MAX_KEYWORDS_COUNT {
        normalized.truncate(MAX_KEYWORDS_COUNT);
    }

    normalized
}

/// API 키 미설정 시 패닉이나 네트워크 호출 없이 직무명과 기술 스택으로 3~5개의 기본 폴백 검색어를 생성합니다.
///
/// - 목적: 사용자가 아직 Gemini API 키를 등록하지 않은 상태에서도 검색 파이프라인에 바로 쓸 수 있는 최소 키워드 셋을 제공합니다.
/// - 입력/인자: `profile_name` - 공백 제거된 목표 직무명, `tech_tags` - 주력 기술 스택 슬라이스
/// - 반환값: 3~5개의 중복 제거된 기본 검색 키워드 `Vec<String>`
/// - 에러: 없음
fn build_fallback_keywords(profile_name: &str, tech_tags: &[String]) -> Vec<String> {
    let mut seeds = Vec::with_capacity(1 + tech_tags.len());
    seeds.push(profile_name.trim().to_string());
    seeds.extend(tech_tags.iter().cloned());
    normalize_and_bound_keywords(seeds, profile_name, tech_tags)
}

/// 직무명을 기반으로 기술스택/툴 입력 UI 노출 필요 여부를 결정적으로 판별합니다.
fn infer_requires_tech_stack(job_title: &str) -> bool {
    let lower = job_title.trim().to_ascii_lowercase();
    const TECH_ROLE_KEYWORDS: &[&str] = &[
        "개발",
        "엔지니어",
        "프로그래머",
        "백엔드",
        "프론트엔드",
        "풀스택",
        "소프트웨어",
        "데이터",
        "머신러닝",
        "devops",
        "인프라",
        "클라우드",
        "보안",
        "qa",
        "테스트",
        "퍼블리셔",
        "ui",
        "ux",
        "디자이너",
        "ios",
        "android",
        "모바일",
        "rust",
        "java",
        "python",
        "react",
        "node",
        "sql",
        "ai",
        "ml",
    ];
    TECH_ROLE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// API 키 미설정 또는 LLM 응답 실패 시 사용하는 결정적 직무 분석 폴백 생성기입니다.
fn build_fallback_expansion(job_title: &str, global_skills: &[String]) -> QueryExpansionResponse {
    let trimmed = job_title.trim();
    let requires_tech_stack = infer_requires_tech_stack(trimmed);
    let queries = if requires_tech_stack {
        build_fallback_keywords(trimmed, global_skills)
    } else {
        build_fallback_keywords(trimmed, &[])
    };

    let (recommended_blacklists, reason) = if requires_tech_stack {
        (
            vec![
                "국비".to_string(),
                "KDT".to_string(),
                "부트캠프".to_string(),
                "교육생".to_string(),
                "파견".to_string(),
                "상주".to_string(),
            ],
            "개발·데이터·디자인 등 기술 스택 및 전문 툴 역량이 요구되는 직무입니다.".to_string(),
        )
    } else {
        (
            vec![
                "TM".to_string(),
                "아웃바운드".to_string(),
                "단순노무".to_string(),
                "전화영업".to_string(),
                "방문판매".to_string(),
                "프리랜서".to_string(),
            ],
            "기술 스택보다 직무 경험 및 자격 요건이 중심인 일반 직무입니다.".to_string(),
        )
    };

    QueryExpansionResponse {
        job_title: trimmed.to_string(),
        queries,
        requires_tech_stack,
        recommended_blacklists,
        reason,
    }
}

/// Gemini 응답 본문에서 `QueryExpansionResponse` JSON 객체를 추출·역직렬화합니다.
#[allow(clippy::result_large_err)]
fn parse_query_expansion_response(
    response_body: &str,
    fallback_job_title: &str,
    trace_id: &str,
) -> Result<QueryExpansionResponse, AppError> {
    let parsed_resp: GeminiResponse = serde_json::from_str(response_body).map_err(|err| {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "PARSE_FAILED",
            format!("Gemini 응답 JSON 역직렬화에 실패했습니다: {err}"),
            trace_id,
        ))
    })?;

    let raw_text = parsed_resp
        .candidates
        .as_deref()
        .and_then(|c| c.first())
        .and_then(|c| c.content.parts.first())
        .map(|p| p.text.as_str())
        .unwrap_or("")
        .trim();

    let cleaned = raw_text
        .strip_prefix("```json")
        .or_else(|| raw_text.strip_prefix("```"))
        .unwrap_or(raw_text)
        .strip_suffix("```")
        .unwrap_or(raw_text)
        .trim();

    let mut expansion: QueryExpansionResponse = serde_json::from_str(cleaned).map_err(|err| {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "PARSE_FAILED",
            format!("직무 분석 JSON 파싱에 실패했습니다: {err}"),
            trace_id,
        ))
    })?;

    if expansion.job_title.trim().is_empty() {
        expansion.job_title = fallback_job_title.to_string();
    }
    Ok(expansion)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use axum::extract::{Query, State};
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::{Json, Router};
    use serde::Deserialize;
    use serde_json::json;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use super::*;
    use crate::repositories::open_in_memory_pool;

    /// 테스트 중 `tracing` 로그 출력을 메모리 버퍼에 캡처하기 위한 공유 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 테스트 버퍼에 기록합니다.
        ///
        /// - 목적: `LLM_WARN_API_KEY_MISSING` 경고 로그와 `trace_id`, 비밀키 미노출 여부를 단언으로 검증합니다.
        /// - 입력/인자: `buf` - 기록할 UTF-8 바이트 슬라이스
        /// - 반환값: 기록된 바이트 길이
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 버퍼 플러시를 수행합니다.
        ///
        /// - 목적: `std::io::Write` 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Gemini API 요청 쿼리 파라미터(`?key=`) 역직렬화용 구조체.
    #[derive(Deserialize)]
    struct GeminiKeyQuery {
        /// 요청 쿼리에 포함된 API 키.
        key: Option<String>,
    }

    /// 로컬 Axum 목 서버를 `127.0.0.1:0`에 바인딩하고 `(base_url, JoinHandle)`을 반환합니다.
    ///
    /// - 목적: 외부 Gemini 네트워크 없이 오프라인으로 HTTP 요청·응답·에러 시나리오를 결정적으로 검증합니다.
    /// - 입력/인자: `app` - 라우트가 구성된 `axum::Router`
    /// - 반환값: `(http://127.0.0.1:{port}, JoinHandle)`
    /// - 에러: 소켓 바인딩 실패 시 패닉
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("Gemini 목 서버 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    /// 즉시 닫힌 로컬 TCP 포트 URL을 생성합니다.
    ///
    /// - 목적: TCP 연결 실패 시 `LLM_ERROR_NETWORK` 매핑과 API 키 미노출을 검증합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 닫힌 포트를 가리키는 `http://127.0.0.1:{port}` 문자열
    /// - 에러: 임시 소켓 바인딩 실패 시 패닉
    fn closed_local_base_url() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("임시 포트 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        drop(listener);
        format!("http://{addr}")
    }

    /// 인메모리 DB의 `app_settings` 행(`id = 1`)에 지정된 `gemini_api_key`를 저장합니다.
    ///
    /// - 목적: 각 테스트 시나리오별로 API 키 유무 및 공백 상태를 설정합니다.
    /// - 입력/인자: `pool` - 인메모리 DB 풀, `api_key` - 저장할 선택적 API 키
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 설정 갱신 실패 시 패닉
    fn seed_api_key(pool: &DbPool, api_key: Option<&str>) {
        let mut settings =
            SettingsRepository::get_settings(pool, "trace-seed-settings").expect("기본 설정 조회 실패");
        settings.gemini_api_key = api_key.map(str::to_string);
        SettingsRepository::update_settings(pool, &settings, "trace-seed-settings")
            .expect("테스트 API 키 저장 실패");
    }

    /// 테스트용 Gemini 정상 응답 JSON 본문을 생성합니다.
    ///
    /// - 목적: `candidates[0].content.parts[0].text` 구조의 표준 응답 JSON을 조립합니다.
    /// - 입력/인자: `inner_text` - 모델이 출력한 텍스트 원문
    /// - 반환값: `serde_json::Value`
    /// - 에러: 없음
    fn mock_gemini_success_body(inner_text: &str) -> serde_json::Value {
        json!({
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": inner_text }
                        ]
                    }
                }
            ]
        })
    }

    /// 시나리오 1: 정상 JSON 배열 응답 파싱, `?key=` 쿼리, `Content-Type: application/json`, `generationConfig`, 단일 `reqwest::Client` 재사용을 검증합니다.
    ///
    /// - 목적: `LlmService`가 규격화된 Gemini 요청을 전송하고 반환된 배열 `["백엔드", "서버 개발", "Backend", "Rust"]`를 정확히 파싱하는지 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario1_normal_json_array_and_client_reuse() {
        #[derive(Default)]
        struct MockState {
            hit_count: AtomicUsize,
            captured_requests: Mutex<Vec<(String, String, serde_json::Value)>>,
        }

        let state = Arc::new(MockState::default());
        let app = Router::new()
            .route(
                "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                post(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Query(q): Query<GeminiKeyQuery>,
                     Json(body): Json<serde_json::Value>| async move {
                        st.hit_count.fetch_add(1, Ordering::SeqCst);
                        let content_type = headers
                            .get(header::CONTENT_TYPE)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        let api_key = q.key.unwrap_or_default();
                        st.captured_requests
                            .lock()
                            .expect("요청 캡처 잠금 실패")
                            .push((api_key, content_type, body));

                        (
                            StatusCode::OK,
                            Json(mock_gemini_success_body(
                                r#"["백엔드", "서버 개발", "Backend", "Rust"]"#,
                            )),
                        )
                    },
                ),
            )
            .with_state(Arc::clone(&state));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-llm-s1").expect("인메모리 DB 생성 실패");
        seed_api_key(&pool, Some("test-gemini-key-s1"));

        let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");
        let request = GenerateKeywordsRequest {
            profile_name: "백엔드 개발자".to_string(),
            tech_tags: vec!["Rust".to_string(), "Axum".to_string()],
        };

        // 동일 서비스 인스턴스로 2회 연속 호출하여 단일 reqwest::Client 재사용을 검증합니다.
        let first = service
            .generate_search_keywords(&pool, &request, "trace-s1-1")
            .await
            .expect("1차 키워드 생성은 성공해야 합니다");
        let second = service
            .generate_search_keywords(&pool, &request, "trace-s1-2")
            .await
            .expect("2차 키워드 생성도 동일 클라이언트로 성공해야 합니다");

        server_handle.abort();

        let expected = vec![
            "백엔드".to_string(),
            "서버 개발".to_string(),
            "Backend".to_string(),
            "Rust".to_string(),
        ];
        assert_eq!(first, expected);
        assert_eq!(second, expected);
        assert_eq!(state.hit_count.load(Ordering::SeqCst), 2);

        let captured = state
            .captured_requests
            .lock()
            .expect("요청 캡처 잠금 실패");
        assert_eq!(captured.len(), 2);
        for (api_key, content_type, body) in captured.iter() {
            assert_eq!(api_key, "test-gemini-key-s1");
            assert!(
                content_type.starts_with("application/json"),
                "Content-Type은 application/json이어야 합니다: {content_type}"
            );
            assert_eq!(
                body["generationConfig"]["response_mime_type"],
                "application/json"
            );
            let prompt_text = body["contents"][0]["parts"][0]["text"]
                .as_str()
                .expect("프롬프트 텍스트가 존재해야 합니다");
            assert!(prompt_text.contains("Target Job Title: 백엔드 개발자"));
            assert!(!prompt_text.contains("Tech Stack:"));
        }
    }

    /// 시나리오 2: 모델이 마크다운 코드블록(```` ```json ````, ```` ``` json ````, ```` ``` ````)으로 감싸 반환해도 순수 배열로 파싱되는지 검증합니다.
    ///
    /// - 목적: `response_mime_type: "application/json"` 지정에도 코드블록이 붙는 회귀 사례를 방어합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario2_markdown_codeblock_wrapping_stripped() {
        let variants = [
            "```json\n[\"Rust\", \"Axum\", \"PostgreSQL\"]\n```",
            "``` json\n[\"Rust\", \"Axum\", \"PostgreSQL\"]\n```",
            "```JSON\n[\"Rust\", \"Axum\", \"PostgreSQL\"]\n```",
            "```\n[\"Rust\", \"Axum\", \"PostgreSQL\"]\n```",
            "  ```json[\"Rust\", \"Axum\", \"PostgreSQL\"]```  ",
        ];

        let idx_counter = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                post({
                    let variants_vec: Vec<String> =
                        variants.iter().map(|s| (*s).to_string()).collect();
                    move |State(counter): State<Arc<AtomicUsize>>| {
                        let idx = counter.fetch_add(1, Ordering::SeqCst);
                        let text = variants_vec[idx].clone();
                        async move { (StatusCode::OK, Json(mock_gemini_success_body(&text))) }
                    }
                }),
            )
            .with_state(Arc::clone(&idx_counter));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-llm-s2").expect("인메모리 DB 생성 실패");
        seed_api_key(&pool, Some("test-gemini-key-s2"));

        let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");
        let request = GenerateKeywordsRequest {
            profile_name: "서버 개발자".to_string(),
            tech_tags: vec!["Rust".to_string()],
        };

        for case_idx in 0..variants.len() {
            let keywords = service
                .generate_search_keywords(&pool, &request, &format!("trace-s2-{case_idx}"))
                .await
                .expect("마크다운 코드블록 래핑 응답도 정상 파싱되어야 합니다");
            assert_eq!(
                keywords,
                vec![
                    "Rust".to_string(),
                    "Axum".to_string(),
                    "PostgreSQL".to_string()
                ]
            );
        }

        server_handle.abort();
    }

    /// 회귀 테스트: 마크다운 코드블록 여는 펜스 직후 멀티바이트 UTF-8 문자(한글 등)가 바이트 인덱스 4를 걸쳐도 패닉 없이 처리되는지 검증합니다.
    ///
    /// - 목적: `strip_markdown_code_fence`에서 `after_open[..4]` 바이트 슬라이싱으로 인한 UTF-8 문자 경계 패닉 재발을 영구 방지합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 패닉 또는 단언 실패 시 테스트 실패
    #[tokio::test]
    async fn test_regression_markdown_codeblock_utf8_multibyte_boundary_no_panic() {
        let payloads = [
            "```\n[\"백엔드\", \"서버 개발\", \"Backend\"]\n```".to_string(),
            "```한글\n[\"A\", \"B\", \"C\"]\n```".to_string(),
        ];
        let idx_counter = Arc::new(AtomicUsize::new(0));

        let app = Router::new()
            .route(
                "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                post(move |State(counter): State<Arc<AtomicUsize>>| {
                    let idx = counter.fetch_add(1, Ordering::SeqCst);
                    let text = payloads[idx].clone();
                    async move { (StatusCode::OK, Json(mock_gemini_success_body(&text))) }
                }),
            )
            .with_state(Arc::clone(&idx_counter));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-llm-utf8-reg").expect("인메모리 DB 생성 실패");
        seed_api_key(&pool, Some("test-gemini-key-utf8-reg"));

        let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");
        let request = GenerateKeywordsRequest {
            profile_name: "백엔드 개발자".to_string(),
            tech_tags: vec!["Rust".to_string()],
        };

        // 케이스 1: ```\n["백엔드", ...] ('백'이 바이트 2..5에 위치) -> 패닉 없이 정상 파싱
        let parsed = service
            .generate_search_keywords(&pool, &request, "trace-utf8-ok")
            .await
            .expect("한글 포함 코드블록 응답이 패닉 없이 정상 파싱되어야 합니다");
        assert_eq!(
            parsed,
            vec![
                "백엔드".to_string(),
                "서버 개발".to_string(),
                "Backend".to_string()
            ]
        );

        // 케이스 2: ```한글\n["A", ...] ('글'이 바이트 3..6에 위치) -> 패닉 없이 LLM_WARN_PARSE_FAILED 반환
        let parse_err = service
            .generate_search_keywords(&pool, &request, "trace-utf8-err")
            .await
            .expect_err("비정상 언어 태그 코드블록은 패닉 없이 LLM_WARN_PARSE_FAILED를 반환해야 합니다");
        let err_resp = parse_err.to_response();
        assert_eq!(err_resp.code, "LLM_WARN_PARSE_FAILED");
        assert_eq!(err_resp.trace_id, "trace-utf8-err");

        server_handle.abort();
    }

    /// 시나리오 3: 3개 미만(빈 문자열 포함) 반환 시 보충, 대소문자 무시 중복 제거, 5개 초과 절단, 빈 직무명 검증을 확인합니다.
    ///
    /// - 목적: 최종 반환 배열 길이가 항상 `3..=5` 범위를 만족하고 대소문자 중복 및 빈 항목이 제거됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario3_under_three_supplement_over_five_cap_and_empty_name() {
        let responses = [
            r#"["백엔드"]"#.to_string(),
            r#"["", "   ", "Rust", "rust"]"#.to_string(),
            r#"["Rust", "rust", "Axum", "PostgreSQL", "Docker", "Kubernetes", "Tokio"]"#
                .to_string(),
        ];
        let idx_counter = Arc::new(AtomicUsize::new(0));

        let app = Router::new()
            .route(
                "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                post(move |State(counter): State<Arc<AtomicUsize>>| {
                    let idx = counter.fetch_add(1, Ordering::SeqCst);
                    let body_text = responses[idx].clone();
                    async move { (StatusCode::OK, Json(mock_gemini_success_body(&body_text))) }
                }),
            )
            .with_state(Arc::clone(&idx_counter));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-llm-s3").expect("인메모리 DB 생성 실패");
        seed_api_key(&pool, Some("test-gemini-key-s3"));

        let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");

        // 1) ["백엔드"] 1건만 반환 -> profile_name 및 tech_tags로 최소 3개 보충
        let under_one = service
            .generate_search_keywords(
                &pool,
                &GenerateKeywordsRequest {
                    profile_name: "백엔드 개발자".to_string(),
                    tech_tags: vec!["Rust".to_string(), "Axum".to_string()],
                },
                "trace-s3-1",
            )
            .await
            .expect("1개 반환 보충 성공");
        assert!((3..=5).contains(&under_one.len()));
        assert_eq!(under_one[0], "백엔드");
        assert!(under_one.contains(&"백엔드 개발자".to_string()));
        assert!(under_one.contains(&"Rust".to_string()));

        // 2) ["", "   ", "Rust", "rust"] -> 빈 문자열 및 중복 제거 후 3개 이상 보충 (태그 없을 때도 접미사 폴백으로 3개 보장)
        let blank_and_dup = service
            .generate_search_keywords(
                &pool,
                &GenerateKeywordsRequest {
                    profile_name: "서버".to_string(),
                    tech_tags: vec![],
                },
                "trace-s3-2",
            )
            .await
            .expect("공백·중복 포함 응답 보충 성공");
        assert!((3..=5).contains(&blank_and_dup.len()));
        assert!(blank_and_dup.iter().all(|kw| !kw.trim().is_empty()));
        assert_eq!(blank_and_dup[0], "Rust");
        assert!(blank_and_dup.contains(&"서버".to_string()));

        // 3) 7개(대소문자 중복 포함) 반환 -> 중복 제거 후 5개로 절단
        let over_five = service
            .generate_search_keywords(
                &pool,
                &GenerateKeywordsRequest {
                    profile_name: "백엔드".to_string(),
                    tech_tags: vec!["Rust".to_string()],
                },
                "trace-s3-3",
            )
            .await
            .expect("5개 초과 응답 절단 성공");
        assert_eq!(
            over_five,
            vec![
                "Rust".to_string(),
                "Axum".to_string(),
                "PostgreSQL".to_string(),
                "Docker".to_string(),
                "Kubernetes".to_string(),
            ]
        );

        // 4) 직무명 공백 입력 시 PROFILE_FIELD_EMPTY_NAME 반환
        let empty_err = service
            .generate_search_keywords(
                &pool,
                &GenerateKeywordsRequest {
                    profile_name: "   \t ".to_string(),
                    tech_tags: vec!["Rust".to_string()],
                },
                "trace-s3-empty",
            )
            .await
            .expect_err("빈 직무명은 PROFILE_FIELD_EMPTY_NAME 에러를 반환해야 합니다");
        let empty_resp = empty_err.to_response();
        assert_eq!(empty_resp.code, "PROFILE_FIELD_EMPTY_NAME");
        assert_eq!(empty_resp.trace_id, "trace-s3-empty");

        server_handle.abort();
    }

    /// 시나리오 4: `gemini_api_key`가 `None`이거나 공백일 때 HTTP 호출 및 패닉 없이 `LLM_WARN_API_KEY_MISSING`을 로깅하고 3~5개 폴백 키워드를 반환하는지 검증합니다.
    ///
    /// - 목적: API 키 미등록 사용자 환경에서의 안전 폴백 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_scenario4_missing_or_blank_api_key_safe_fallback_and_warning_log() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = TestLogBuffer(Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let hit_count = Arc::new(AtomicUsize::new(0));

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let app = Router::new()
                    .route(
                        "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                        post(|State(hits): State<Arc<AtomicUsize>>| async move {
                            hits.fetch_add(1, Ordering::SeqCst);
                            (StatusCode::OK, Json(mock_gemini_success_body(r#"["UNUSED"]"#)))
                        }),
                    )
                    .with_state(Arc::clone(&hit_count));

                let (base_url, server_handle) = spawn_mock_server(app).await;
                let pool = open_in_memory_pool("trace-llm-s4").expect("인메모리 DB 생성 실패");
                let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");

                // None과 공백 문자열 두 케이스 모두 검증합니다.
                seed_api_key(&pool, None);
                let req_with_tags = GenerateKeywordsRequest {
                    profile_name: "백엔드 개발자".to_string(),
                    tech_tags: vec!["Rust".to_string(), "PostgreSQL".to_string()],
                };

                let fallback_none = service
                    .generate_search_keywords(&pool, &req_with_tags, "trace-s4-none")
                    .await
                    .expect("API 키 None 시 폴백 키워드를 반환해야 합니다");
                assert_eq!(
                    fallback_none,
                    vec![
                        "백엔드 개발자".to_string(),
                        "Rust".to_string(),
                        "PostgreSQL".to_string(),
                    ]
                );

                seed_api_key(&pool, Some("   \t  "));
                let req_no_tags = GenerateKeywordsRequest {
                    profile_name: "백엔드".to_string(),
                    tech_tags: vec![],
                };
                let fallback_blank = service
                    .generate_search_keywords(&pool, &req_no_tags, "trace-s4-blank")
                    .await
                    .expect("API 키 공백 시에도 폴백 키워드를 반환해야 합니다");
                assert_eq!(
                    fallback_blank,
                    vec![
                        "백엔드".to_string(),
                        "백엔드 개발자".to_string(),
                        "백엔드 엔지니어".to_string(),
                    ]
                );

                server_handle.abort();
            });
        });

        // API 키가 없을 때는 HTTP 요청이 단 1회도 발생하지 않아야 합니다.
        assert_eq!(hit_count.load(Ordering::SeqCst), 0);

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");
        assert!(
            log_output.contains("LLM_WARN_API_KEY_MISSING"),
            "LLM_WARN_API_KEY_MISSING 경고 로그가 기록되어야 합니다:\n{log_output}"
        );
        assert!(
            log_output.contains("[trace-s4-none]"),
            "trace-s4-none가 경고 로그에 포함되어야 합니다:\n{log_output}"
        );
        assert!(
            log_output.contains("[trace-s4-blank]"),
            "trace-s4-blank가 경고 로그에 포함되어야 합니다:\n{log_output}"
        );
    }

    /// 시나리오 5: 401/403, 429, 네트워크/타임아웃, 잘못된 JSON 파싱 실패 매핑과 로그/에러 메시지 내 API 키 비노출을 검증합니다.
    ///
    /// - 목적: 인증/한도/네트워크/파싱 장애 시 규격화된 에러 코드와 `trace_id`를 반환하며 시크릿 키가 절대 유출되지 않음을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_scenario5_error_mapping_and_api_key_non_leakage() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = TestLogBuffer(Arc::clone(&buffer));
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let secret_key = "SUPER-SECRET-GEMINI-KEY-DO-NOT-LEAK";

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let mode = Arc::new(Mutex::new("401"));

                let app = Router::new()
                    .route(
                        "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                        post(|State(st): State<Arc<Mutex<&'static str>>>| async move {
                            let current = *st.lock().expect("모드 잠금 실패");
                            match current {
                                "401" => (StatusCode::UNAUTHORIZED, "unauthorized".to_string()),
                                "403" => (StatusCode::FORBIDDEN, "forbidden".to_string()),
                                "429" => (StatusCode::TOO_MANY_REQUESTS, "rate limit".to_string()),
                                "500" => (
                                    StatusCode::INTERNAL_SERVER_ERROR,
                                    "internal error".to_string(),
                                ),
                                "body_error_429" => (
                                    StatusCode::OK,
                                    json!({
                                        "error": {
                                            "code": 429,
                                            "message": "Quota exceeded",
                                            "status": "RESOURCE_EXHAUSTED"
                                        }
                                    })
                                    .to_string(),
                                ),
                                "bad_envelope" => (StatusCode::OK, "{not-valid-json".to_string()),
                                "empty_candidates" => {
                                    (StatusCode::OK, json!({ "candidates": [] }).to_string())
                                }
                                "bad_inner_json" => (
                                    StatusCode::OK,
                                    mock_gemini_success_body("not a json array").to_string(),
                                ),
                                "slow" => {
                                    tokio::time::sleep(Duration::from_millis(250)).await;
                                    (
                                        StatusCode::OK,
                                        mock_gemini_success_body(r#"["늦은 응답"]"#).to_string(),
                                    )
                                }
                                _ => (
                                    StatusCode::OK,
                                    mock_gemini_success_body(r#"["A","B","C"]"#).to_string(),
                                ),
                            }
                        }),
                    )
                    .with_state(Arc::clone(&mode));

                let (base_url, server_handle) = spawn_mock_server(app).await;
                let pool = open_in_memory_pool("trace-llm-s5").expect("인메모리 DB 생성 실패");
                seed_api_key(&pool, Some(secret_key));

                let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");
                let req = GenerateKeywordsRequest {
                    profile_name: "백엔드 개발자".to_string(),
                    tech_tags: vec!["Rust".to_string()],
                };

                let cases = [
                    ("401", "LLM_WARN_UNAUTHORIZED", "trace-s5-401"),
                    ("403", "LLM_WARN_UNAUTHORIZED", "trace-s5-403"),
                    ("429", "LLM_WARN_RATE_LIMIT", "trace-s5-429"),
                    ("500", "LLM_ERROR_NETWORK", "trace-s5-500"),
                    ("body_error_429", "LLM_WARN_RATE_LIMIT", "trace-s5-body-429"),
                    ("bad_envelope", "LLM_WARN_PARSE_FAILED", "trace-s5-bad-env"),
                    (
                        "empty_candidates",
                        "LLM_WARN_PARSE_FAILED",
                        "trace-s5-empty-cand",
                    ),
                    ("bad_inner_json", "LLM_WARN_PARSE_FAILED", "trace-s5-bad-inner"),
                ];

                for (case_mode, expected_code, trace_id) in cases {
                    *mode.lock().expect("모드 잠금 실패") = case_mode;
                    let err = service
                        .generate_search_keywords(&pool, &req, trace_id)
                        .await
                        .expect_err("오류 시나리오는 Err를 반환해야 합니다");
                    let resp = err.to_response();
                    assert_eq!(resp.code, expected_code, "케이스={case_mode}");
                    assert_eq!(resp.trace_id, trace_id);
                    assert!(
                        !resp.message.contains(secret_key),
                        "에러 메시지에 API 키가 노출되면 안 됩니다: {}",
                        resp.message
                    );
                    assert!(
                        !err.to_string().contains(secret_key),
                        "Display 출력에 API 키가 노출되면 안 됩니다: {err}"
                    );
                }

                // 타임아웃 발생 시 LLM_ERROR_NETWORK 매핑 및 API 키 비노출 검증
                *mode.lock().expect("모드 잠금 실패") = "slow";
                let timeout_service = LlmService::with_config(LlmConfig {
                    base_url: base_url.clone(),
                    model: DEFAULT_GEMINI_MODEL.to_string(),
                    request_timeout: Duration::from_millis(60),
                })
                .expect("타임아웃 테스트 서비스 생성 실패");

                let timeout_err = timeout_service
                    .generate_search_keywords(&pool, &req, "trace-s5-timeout")
                    .await
                    .expect_err("타임아웃 시 LLM_ERROR_NETWORK가 반환되어야 합니다");
                let timeout_resp = timeout_err.to_response();
                assert_eq!(timeout_resp.code, "LLM_ERROR_NETWORK");
                assert_eq!(timeout_resp.trace_id, "trace-s5-timeout");
                assert!(!timeout_resp.message.contains(secret_key));
                assert!(!timeout_err.to_string().contains(secret_key));

                server_handle.abort();

                // 닫힌 로컬 포트 연결 실패 시 LLM_ERROR_NETWORK 매핑 및 API 키 비노출 검증
                let closed_service = LlmService::with_base_url(closed_local_base_url())
                    .expect("닫힌 포트 서비스 생성 실패");
                let conn_err = closed_service
                    .generate_search_keywords(&pool, &req, "trace-s5-closed")
                    .await
                    .expect_err("연결 실패 시 LLM_ERROR_NETWORK가 반환되어야 합니다");
                let conn_resp = conn_err.to_response();
                assert_eq!(conn_resp.code, "LLM_ERROR_NETWORK");
                assert_eq!(conn_resp.trace_id, "trace-s5-closed");
                assert!(!conn_resp.message.contains(secret_key));
                assert!(!conn_err.to_string().contains(secret_key));
            });
        });

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");
        let llm_service_logs: Vec<&str> = log_output
            .lines()
            .filter(|line| line.contains("[job_pilot::services::llm_service]"))
            .collect();
        assert!(
            !llm_service_logs.is_empty(),
            "LlmService 오류 로그가 최소 1건 이상 기록되어야 합니다:\n{log_output}"
        );
        for line in llm_service_logs {
            assert!(
                !line.contains(secret_key) && !line.contains("?key="),
                "LlmService tracing 로그에 API 키 또는 ?key= 쿼리가 절대 노출되면 안 됩니다: {line}"
            );
        }
    }

    /// 필수 산출물 검증: 직렬화된 `GeminiRequest` JSON 덤프와 최종 `generate_search_keywords` `Vec<String>` JSON 덤프를 생성·검증·출력합니다.
    ///
    /// - 목적: `TASK_SPEC.md` 4단계 필수 실측 산출물 2종(`GeminiRequest` 페이로드 및 최종 3~5개 키워드 배열)을 `--nocapture` 실행 시 명확한 마커와 함께 출력하고 스키마를 단언합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 직렬화 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_mandatory_deliverables_gemini_request_and_output_json_dumps() {
        let app = Router::new().route(
            "/v1beta/models/gemini-3.5-flash-lite:generateContent",
            post(|| async move {
                (
                    StatusCode::OK,
                    Json(mock_gemini_success_body(
                        "```json\n[\"백엔드 개발자\", \"서버 개발\", \"Rust 백엔드\", \"Axum\"]\n```",
                    )),
                )
            }),
        );

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-llm-deliverables").expect("인메모리 DB 생성 실패");
        seed_api_key(&pool, Some("deliverable-test-api-key"));

        let service = LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");
        let request = GenerateKeywordsRequest {
            profile_name: "백엔드 개발자".to_string(),
            tech_tags: vec![
                "Rust".to_string(),
                "Axum".to_string(),
                "PostgreSQL".to_string(),
            ],
        };

        let gemini_request = service.build_gemini_request(&request);
        let gemini_request_pretty =
            serde_json::to_string_pretty(&gemini_request).expect("GeminiRequest JSON 직렬화 실패");
        let gemini_request_value: serde_json::Value =
            serde_json::from_str(&gemini_request_pretty).expect("직렬화된 요청 JSON 재파싱 실패");
        assert_eq!(
            gemini_request_value["generationConfig"]["response_mime_type"],
            "application/json"
        );
        assert!(gemini_request_value["generationConfig"]["temperature"].is_number());

        let keywords = service
            .generate_search_keywords(&pool, &request, "trace-deliverable-06")
            .await
            .expect("필수 산출물 테스트의 키워드 생성은 성공해야 합니다");
        server_handle.abort();

        assert!((3..=5).contains(&keywords.len()));
        let keywords_pretty =
            serde_json::to_string_pretty(&keywords).expect("키워드 Vec<String> JSON 직렬화 실패");

        println!("=== DELIVERABLE 1: GeminiRequest JSON ===");
        println!("{gemini_request_pretty}");
        println!("=== END DELIVERABLE 1 ===");
        println!("=== DELIVERABLE 2: generate_search_keywords Vec<String> JSON ===");
        println!("{keywords_pretty}");
        println!("=== END DELIVERABLE 2 ===");
    }

    /// Task 14 시나리오 1: 비개발 직무("콘텐츠 마케터") 분석 시 `requires_tech_stack == false`와 마케팅 맞춤 기피어를 반환하는지 검증합니다.
    #[tokio::test]
    async fn test_expand_job_profile_content_marketer_hides_tech_stack() {
        let pool = open_in_memory_pool("expand-marketer").expect("인메모리 풀 생성 실패");
        let service = LlmService::new().expect("LlmService 생성 실패");
        let expansion = service
            .expand_job_profile(&pool, "콘텐츠 마케터", &[], "trace-expand-marketer")
            .await
            .expect("마케터 직무 분석 성공");

        assert_eq!(expansion.job_title, "콘텐츠 마케터");
        assert!(!expansion.requires_tech_stack);
        assert!(expansion.recommended_blacklists.contains(&"TM".to_string()));
        assert!(expansion
            .recommended_blacklists
            .contains(&"아웃바운드".to_string()));
        println!(
            "MARKETER_EXPANSION={}",
            serde_json::to_string_pretty(&expansion).unwrap()
        );
    }

    /// Task 14 시나리오 2: 개발 직무("백엔드 개발자") 분석 시 `requires_tech_stack == true`와 개발 맞춤 기피어를 반환하는지 검증합니다.
    #[tokio::test]
    async fn test_expand_job_profile_backend_developer_shows_tech_stack() {
        let pool = open_in_memory_pool("expand-backend").expect("인메모리 풀 생성 실패");
        let service = LlmService::new().expect("LlmService 생성 실패");
        let expansion = service
            .expand_job_profile(
                &pool,
                "백엔드 개발자",
                &["Java".to_string(), "Spring".to_string()],
                "trace-expand-backend",
            )
            .await
            .expect("백엔드 직무 분석 성공");

        assert_eq!(expansion.job_title, "백엔드 개발자");
        assert!(expansion.requires_tech_stack);
        assert!(expansion.recommended_blacklists.contains(&"국비".to_string()));
        println!(
            "BACKEND_EXPANSION={}",
            serde_json::to_string_pretty(&expansion).unwrap()
        );
    }
}

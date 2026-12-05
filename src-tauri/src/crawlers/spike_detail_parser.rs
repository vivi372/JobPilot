//! 3사(사람인, 잡코리아, 인크루트) 공고 상세 페이지 HTML 덤프 기반 스파이크 파서 및 검증 모듈.

use scraper::{Html, Selector};

use crate::crawlers::spike_parser::decode_incruit_bytes;
use crate::helpers::tech_stack_helper::{
    detect_remote_type, extract_section_summaries, extract_tech_tags,
};
use crate::helpers::text_cleaner_helper::clean_text;

/// 3사 공고 상세 페이지에서 공통으로 추출하는 정형화된 상세 정보 DTO.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JobDetailParsed {
    /// 재택근무 형태 (`0`: 일반출근, `1`: 하이브리드/유연, `2`: 풀재택).
    pub is_remote: i32,
    /// 본문에서 추출된 매칭용 기술 스택 리스트.
    pub tech_tags: Vec<String>,
    /// 담당 업무 요약 (불릿 포인트 정제).
    pub main_tasks: Option<String>,
    /// 자격 요건 요약.
    pub qualifications: Option<String>,
    /// 우대 사항 요약.
    pub preferred_skills: Option<String>,
    /// 외부 접수 여부 (`true`: 자사몰/이메일 등 외부 접수, `false`: 플랫폼 즉시 지원).
    pub is_external_apply: bool,
    /// 통이미지/스크립트/iframe 구조로 본문 텍스트 추출이 제한될 경우 `true`.
    pub is_fallback: bool,
    /// 상세 페이지에 공개된 지원자 수(비공개/`**`/로그인 필요 시 `None`).
    #[serde(default)]
    pub applicants_count: Option<i32>,
}

/// 상세 페이지 DOM(`#apply_cnt` 등)에서 숫자형 지원자 수를 안전하게 추출합니다.
fn extract_detail_applicants_count(document: &Html, selectors: &[&str]) -> Option<i32> {
    for raw_sel in selectors {
        let Ok(sel) = Selector::parse(raw_sel) else {
            continue;
        };
        for el in document.select(&sel) {
            let text = clean_text(&el.text().collect::<String>());
            if text.is_empty() || text.contains('*') {
                continue;
            }
            let digits: String = text.chars().filter(|ch| ch.is_ascii_digit()).collect();
            if let Ok(count) = digits.parse::<i32>() {
                if count > 0 {
                    return Some(count);
                }
            }
        }
    }
    None
}

/// HTML 조각 내 `<br>` 태그 등을 줄바꿈으로 치환한 뒤 텍스트 노드를 결합합니다.
///
/// - 목적: JSON-LD `description`이나 본문 HTML에서 섹션 요약(`extract_section_summaries`)이 줄 단위로 동작하도록 줄바꿈을 보존합니다.
/// - 입력/인자: `fragment_html` - HTML 조각 문자열
/// - 반환값: 줄바꿈이 유지된 순수 텍스트 문자열
/// - 에러: 없음
fn html_fragment_to_lines(fragment_html: &str) -> String {
    let with_newlines = fragment_html
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("</p>", "\n")
        .replace("</li>", "\n")
        .replace("</div>", "\n")
        .replace("</tr>", "\n");
    let doc = Html::parse_fragment(&with_newlines);
    doc.root_element().text().collect()
}

/// HTML 내 `<script type="application/ld+json">` 블록에서 `JobPosting` 메타데이터(`description`, `directApply`)를 추출합니다.
///
/// - 목적: SSR/CSR 프레임워크나 iframe 상세 페이지에서 본문 셀렉터가 비어 있을 때 표준 Schema.org 메타데이터로 보완합니다.
/// - 입력/인자: `document` - 파싱된 `scraper::Html` 문서 참조
/// - 반환값: `(description_lines, direct_apply_opt)` 튜플
/// - 에러: JSON 파싱 실패 시 안전하게 무시하고 `(None, None)` 반환
fn extract_job_posting_ld_json(document: &Html) -> (Option<String>, Option<bool>) {
    let Ok(script_sel) = Selector::parse(r#"script[type="application/ld+json"]"#) else {
        return (None, None);
    };

    for script in document.select(&script_sel) {
        let raw_json: String = script.text().collect();
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw_json.trim()) else {
            continue;
        };

        let is_job_posting = value
            .get("@type")
            .and_then(|v| v.as_str())
            .is_some_and(|t| t == "JobPosting");
        if !is_job_posting {
            continue;
        }

        let description = value
            .get("description")
            .and_then(|v| v.as_str())
            .map(html_fragment_to_lines)
            .filter(|s| !clean_text(s).is_empty());
        let direct_apply = value.get("directApply").and_then(|v| v.as_bool());
        return (description, direct_apply);
    }

    (None, None)
}

/// HTML 문서의 `<meta name="description">` 또는 `<meta property="og:description">` 콘텐츠를 추출합니다.
///
/// - 목적: 본문과 JSON-LD 모두 부족할 때 요약 메타 태그에서 최소한의 직무/기술 키워드를 확보합니다.
/// - 입력/인자: `document` - 파싱된 `scraper::Html` 문서 참조
/// - 반환값: 추출된 메타 설명 문자열 (없으면 `None`)
/// - 에러: 없음
fn extract_meta_description(document: &Html) -> Option<String> {
    for css in [
        r#"meta[name="description"]"#,
        r#"meta[property="og:description"]"#,
    ] {
        if let Ok(sel) = Selector::parse(css) {
            if let Some(el) = document.select(&sel).next() {
                if let Some(content) = el.value().attr("content") {
                    let cleaned = clean_text(content);
                    if !cleaned.is_empty() {
                        return Some(cleaned);
                    }
                }
            }
        }
    }
    None
}

/// CSS 셀렉터 목록 중 가장 먼저 매칭되는 컨테이너들의 HTML 조각을 줄바꿈 텍스트와 이미지 개수로 추출합니다.
///
/// - 목적: 플랫폼별 후보 본문 셀렉터들을 순차 탐색해 텍스트와 `<img>` 태그 존재 여부를 함께 판정합니다.
/// - 입력/인자: `document` - HTML 문서 참조, `selectors` - 후보 CSS 셀렉터 슬라이스
/// - 반환값: `(결합된 본문 텍스트, 본문 내 <img> 개수, 매칭된 컨테이너 존재 여부)`
/// - 에러: 없음
fn extract_body_from_selectors(document: &Html, selectors: &[&str]) -> (String, usize, bool) {
    let img_sel = Selector::parse("img").ok();
    let mut texts = Vec::new();
    let mut img_count = 0usize;
    let mut found = false;

    for css in selectors {
        let Ok(sel) = Selector::parse(css) else {
            continue;
        };
        for el in document.select(&sel) {
            found = true;
            if let Some(ref isel) = img_sel {
                img_count += el.select(isel).count();
            }
            let lines = html_fragment_to_lines(&el.inner_html());
            if !clean_text(&lines).is_empty() {
                texts.push(lines);
            }
        }
        if !texts.is_empty() {
            break;
        }
    }

    (texts.join("\n"), img_count, found)
}

/// 사람인 공고 상세 페이지 HTML을 파싱하여 `JobDetailParsed`로 반환합니다.
///
/// - 목적: `div.user_content`, `div.wrap_jv_cont`, `div.jv_detail` 및 지원 버튼/메타 정보를 분석해 재택 여부, 기술 스택, 섹션 요약, 외부 접수 및 통이미지 폴백 여부를 추출합니다.
/// - 입력/인자: `html` - 사람인 상세 HTML 문자열
/// - 반환값: 추출된 `JobDetailParsed` (빈/손상 HTML 시 패닉 없이 기본값 반환)
/// - 에러: 없음
pub fn parse_saramin_detail_html(html: &str) -> JobDetailParsed {
    if html.trim().is_empty() {
        return JobDetailParsed::default();
    }

    let document = Html::parse_document(html);
    let (body_text, body_img_count, found_container) = extract_body_from_selectors(
        &document,
        &["div.user_content", "div.wrap_jv_cont", "div.jv_detail"],
    );

    let (ld_desc, ld_direct) = extract_job_posting_ld_json(&document);
    let meta_desc = extract_meta_description(&document);

    // 사람인 외부/즉시 지원 버튼 및 메타 키워드 검사
    let mut apply_text = String::new();
    for css in [
        "div.wrap_jv_header .btn_apply",
        "a.btn_apply",
        "span.sri_btn_homepage_apply",
        "span.sri_btn_immediately",
    ] {
        if let Ok(sel) = Selector::parse(css) {
            for el in document.select(&sel) {
                apply_text.push(' ');
                apply_text.push_str(&clean_text(&el.text().collect::<String>()));
            }
        }
    }

    let is_external_apply = apply_text.contains("홈페이지")
        || apply_text.contains("자사")
        || ld_direct == Some(false);

    // 본문 텍스트가 50자 미만이고 이미지 또는 비동기 상세 컨테이너만 있는 경우 통이미지/폴백 처리합니다.
    let total_img_count = if found_container {
        body_img_count
    } else {
        Selector::parse("img")
            .ok()
            .map_or(0, |sel| document.select(&sel).count())
    };
    let body_char_count = clean_text(&body_text).chars().count();
    let is_fallback = body_char_count < 50 && (total_img_count > 0 || !found_container);

    let mut combined_text = body_text.clone();
    if let Some(ref desc) = ld_desc {
        combined_text.push('\n');
        combined_text.push_str(desc);
    }
    if let Some(ref meta) = meta_desc {
        combined_text.push('\n');
        combined_text.push_str(meta);
    }
    // 사람인 외곽 페이지의 title_ner 메타 필드도 보조 키워드 소스로 활용합니다.
    if combined_text.trim().is_empty() {
        combined_text = String::new();
    }

    // 통이미지 전용 공고(본문/메타 텍스트 모두 빈약한 이미지 공고)에서는 오탐 방지를 위해 기술 스택을 비웁니다.
    // 또한 하단 추천/연관 공고 키워드 혼입을 막기 위해 전체 raw HTML 스캔은 수행하지 않습니다.
    let meaningful_text_len = clean_text(&combined_text).chars().count();
    let tech_tags = if is_fallback && meaningful_text_len < 50 {
        Vec::new()
    } else {
        extract_tech_tags(&combined_text)
    };

    let is_remote = detect_remote_type(&combined_text);
    let (main_tasks, qualifications, preferred_skills) = extract_section_summaries(&combined_text);
    let applicants_count = extract_detail_applicants_count(
        &document,
        &[".jv_statics .count", ".apply_cnt", "#apply_cnt"],
    );

    JobDetailParsed {
        is_remote,
        tech_tags,
        main_tasks,
        qualifications,
        preferred_skills,
        is_external_apply,
        is_fallback,
        applicants_count,
    }
}

/// 잡코리아 공고 상세 페이지 HTML을 파싱하여 `JobDetailParsed`로 반환합니다.
///
/// - 목적: `div.art-detail`, `div#gi-view-desc` 및 Next.js `data-jobview-section`/`JobPosting` JSON-LD를 분석해 상세 정보를 추출합니다.
/// - 입력/인자: `html` - 잡코리아 상세 HTML 문자열
/// - 반환값: 추출된 `JobDetailParsed` (빈/손상 HTML 시 패닉 없이 기본값 반환)
/// - 에러: 없음
pub fn parse_jobkorea_detail_html(html: &str) -> JobDetailParsed {
    if html.trim().is_empty() {
        return JobDetailParsed::default();
    }

    let document = Html::parse_document(html);
    let (mut body_text, body_img_count, mut found_container) = extract_body_from_selectors(
        &document,
        &[
            "div#detail-content",
            "div.view-content-detail",
            "article.view-content",
            "div.art-detail",
            "div#gi-view-desc",
            "div.detail-content",
            "div.view-content",
            "div.detail_wrap",
            "div.tplJob",
            "div.secRead",
            "div.content",
            r#"div[data-jobview-section="recruitment_info"]"#,
            r#"div[data-jobview-section="qualification"]"#,
            r#"div[data-jobview-section="skill"]"#,
            r#"div[data-jobview-section="preferred"]"#,
            r#"div[data-jobview-section="main_task"]"#,
        ],
    );

    // GI_Read_Comtn_View 등 iframe 본문 전용 응답(상단 GNB/추천 공고 껍데기 없음)에서는 body 텍스트를 직접 추출합니다.
    let is_shell_page = Selector::parse(r#"header[data-slot="gnb-header"], div#details-section"#)
        .ok()
        .is_some_and(|sel| document.select(&sel).next().is_some());
    if !found_container && !is_shell_page {
        let (fallback_body, _, body_found) = extract_body_from_selectors(&document, &["body"]);
        if body_found && !clean_text(&fallback_body).is_empty() {
            body_text = fallback_body;
            found_container = true;
        }
    }

    let (ld_desc, ld_direct) = extract_job_posting_ld_json(&document);
    let meta_desc = extract_meta_description(&document);

    // 모집요강 + 지원자격 + 스킬/우대/주요업무 섹션을 함께 결합해 요약 및 기술스택 추출 품질을 높입니다.
    let mut section_text = String::new();
    for css in [
        r#"div[data-jobview-section="recruitment_info"]"#,
        r#"div[data-jobview-section="qualification"]"#,
        r#"div[data-jobview-section="skill"]"#,
        r#"div[data-jobview-section="preferred"]"#,
        r#"div[data-jobview-section="main_task"]"#,
        r#"div[data-jobview-section="application_info"]"#,
    ] {
        if let Ok(sel) = Selector::parse(css) {
            for el in document.select(&sel) {
                section_text.push('\n');
                section_text.push_str(&html_fragment_to_lines(&el.inner_html()));
            }
        }
    }

    let mut apply_text = String::new();
    for css in [
        "div.dev-btn-apply",
        "button.btn-apply",
        r#"div[data-jobview-section="application_info"]"#,
    ] {
        if let Ok(sel) = Selector::parse(css) {
            for el in document.select(&sel) {
                apply_text.push(' ');
                apply_text.push_str(&clean_text(&el.text().collect::<String>()));
            }
        }
    }

    let is_external_apply = apply_text.contains("자사 홈페이지")
        || apply_text.contains("홈페이지 지원")
        || apply_text.contains("이메일 접수")
        || ld_direct == Some(false);

    let has_iframe_viewer = Selector::parse("div#details-section, iframe")
        .ok()
        .is_some_and(|sel| document.select(&sel).next().is_some());
    let body_char_count = clean_text(&body_text).chars().count();
    let is_fallback = (body_char_count < 50 && (body_img_count > 0 || !found_container))
        || (has_iframe_viewer && body_char_count < 50);

    let mut combined_text = String::new();
    for part in [
        Some(body_text.as_str()),
        Some(section_text.as_str()),
        ld_desc.as_deref(),
        meta_desc.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if !clean_text(part).is_empty() {
            combined_text.push('\n');
            combined_text.push_str(part);
        }
    }

    let meaningful_len = clean_text(&combined_text).chars().count();
    let mut tech_tags = if is_fallback && meaningful_len < 50 {
        Vec::new()
    } else {
        extract_tech_tags(&combined_text)
    };

    // 잡코리아 전용 기술스택 목록(ul.view-content-detail-skill li)이 있으면 우선 반영합니다.
    if let Ok(skill_sel) = Selector::parse("ul.view-content-detail-skill li") {
        for el in document.select(&skill_sel) {
            let raw_tag = clean_text(&el.text().collect::<String>());
            if raw_tag.is_empty() {
                continue;
            }
            let normalized = extract_tech_tags(&raw_tag);
            if !normalized.is_empty() {
                for tag in normalized {
                    if !tech_tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                        tech_tags.push(tag);
                    }
                }
            } else if !tech_tags.iter().any(|t| t.eq_ignore_ascii_case(&raw_tag)) {
                tech_tags.push(raw_tag);
            }
        }
    }

    let is_remote = detect_remote_type(&combined_text);
    let (mut main_tasks, mut qualifications, preferred_skills) =
        extract_section_summaries(&combined_text);

    // 섹션 헤더가 명시되지 않은 경우 JSON-LD 설명을 주요 업무 요약 폴백으로 보관합니다.
    if main_tasks.is_none() {
        if let Some(ref desc) = ld_desc {
            main_tasks = Some(clean_text(desc));
        }
    }
    if qualifications.is_none() && !clean_text(&section_text).is_empty() {
        qualifications = Some(clean_text(&section_text).chars().take(240).collect());
    }
    let applicants_count = extract_detail_applicants_count(
        &document,
        &["[data-test='applicant-count']", ".applicantCount", "#apply_cnt"],
    );

    JobDetailParsed {
        is_remote,
        tech_tags,
        main_tasks,
        qualifications,
        preferred_skills,
        is_external_apply,
        is_fallback,
        applicants_count,
    }
}

/// 인크루트 공고 상세 페이지 HTML(또는 EUC-KR 원시 바이트)을 파싱하여 `JobDetailParsed`로 반환합니다.
///
/// - 목적: `iframe#job_content_frame` 감지 시 상단 `table.view_table`과 `JobPosting` JSON-LD를 우선 파싱하고 `is_fallback = true`를 설정합니다.
/// - 입력/인자: `html` - UTF-8로 디코딩된 인크루트 상세 HTML 문자열
/// - 반환값: 추출된 `JobDetailParsed`
/// - 에러: 없음
pub fn parse_incruit_detail_html(html: &str) -> JobDetailParsed {
    if html.trim().is_empty() {
        return JobDetailParsed::default();
    }

    let document = Html::parse_document(html);
    let has_iframe = Selector::parse("iframe#job_content_frame, iframe")
        .ok()
        .is_some_and(|sel| document.select(&sel).next().is_some());

    let (body_text, body_img_count, found_container) = extract_body_from_selectors(
        &document,
        &[
            "div.jc_detail_view",
            "div.view_info_wrap",
            "div#jobdetail_view",
            "table.view_table",
        ],
    );

    let (ld_desc, ld_direct) = extract_job_posting_ld_json(&document);
    let meta_desc = extract_meta_description(&document);

    let is_external_apply = html.contains("홈페이지 지원")
        || html.contains("자사 양식")
        || ld_direct == Some(false);

    let body_char_count = clean_text(&body_text).chars().count();
    let is_fallback =
        has_iframe || (body_char_count < 50 && (body_img_count > 0 || !found_container));

    let mut combined_text = String::new();
    for part in [
        Some(body_text.as_str()),
        ld_desc.as_deref(),
        meta_desc.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if !clean_text(part).is_empty() {
            combined_text.push('\n');
            combined_text.push_str(part);
        }
    }

    let meaningful_len = clean_text(&combined_text).chars().count();
    let mut tech_tags = if is_fallback && meaningful_len < 50 {
        Vec::new()
    } else {
        extract_tech_tags(&combined_text)
    };

    // 잡코리아 전용 기술스택 목록(ul.view-content-detail-skill li)이 있으면 우선 반영합니다.
    if let Ok(skill_sel) = Selector::parse("ul.view-content-detail-skill li") {
        for el in document.select(&skill_sel) {
            let raw_tag = clean_text(&el.text().collect::<String>());
            if raw_tag.is_empty() {
                continue;
            }
            let normalized = extract_tech_tags(&raw_tag);
            if !normalized.is_empty() {
                for tag in normalized {
                    if !tech_tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                        tech_tags.push(tag);
                    }
                }
            } else if !tech_tags.iter().any(|t| t.eq_ignore_ascii_case(&raw_tag)) {
                tech_tags.push(raw_tag);
            }
        }
    }

    let is_remote = detect_remote_type(&combined_text);
    let (mut main_tasks, qualifications, preferred_skills) =
        extract_section_summaries(&combined_text);

    if main_tasks.is_none() {
        if let Some(ref desc) = ld_desc {
            main_tasks = Some(clean_text(desc).chars().take(240).collect());
        }
    }
    let applicants_count = extract_detail_applicants_count(&document, &["#apply_cnt"]);

    JobDetailParsed {
        is_remote,
        tech_tags,
        main_tasks,
        qualifications,
        preferred_skills,
        is_external_apply,
        is_fallback,
        applicants_count,
    }
}

/// 인크루트 상세 페이지 원시 바이트(`EUC-KR` 또는 `UTF-8`)를 디코딩해 파싱합니다.
///
/// - 목적: 네트워크 응답이나 로컬 덤프 바이트에서 한글 깨짐 없이 `parse_incruit_detail_html`을 실행합니다.
/// - 입력/인자: `bytes` - 인크루트 상세 페이지 원시 바이트 슬라이스
/// - 반환값: 추출된 `JobDetailParsed`
/// - 에러: 없음
pub fn parse_incruit_detail_bytes(bytes: &[u8]) -> JobDetailParsed {
    if bytes.is_empty() {
        return JobDetailParsed::default();
    }
    let html = decode_incruit_bytes(bytes);
    parse_incruit_detail_html(&html)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 사람인 실측 상세 HTML 덤프(`fixtures/detail_saramin_sample.html`) 파싱 및 기술스택/재택 판별을 검증합니다.
    #[test]
    fn saramin_detail_fixture_parses_tech_tags_and_remote_safely() {
        let html = include_str!("../../../fixtures/detail_saramin_sample.html");
        let parsed = parse_saramin_detail_html(html);

        assert!(
            parsed.is_fallback && parsed.tech_tags.is_empty(),
            "사람인 외곽 view 셸(view-detail 폴백 대상)에서는 하단 추천 공고(recruit_list) 태그가 혼입되지 않아야 합니다"
        );
        assert!(
            (0..=2).contains(&parsed.is_remote),
            "is_remote 값은 0~2 범위여야 합니다: {}",
            parsed.is_remote
        );
    }

    /// 잡코리아 실측 상세 HTML 덤프(`fixtures/detail_jobkorea_sample.html`)의 요약 및 지원 방식 추출을 검증합니다.
    #[test]
    fn jobkorea_detail_fixture_parses_summary_and_apply_type() {
        let html = include_str!("../../../fixtures/detail_jobkorea_sample.html");
        let parsed = parse_jobkorea_detail_html(html);

        assert!(
            parsed.main_tasks.is_some(),
            "잡코리아 상세 페이지에서 main_tasks 요약이 추출되어야 합니다"
        );
        assert!(
            !parsed.is_external_apply,
            "오픈서베이 공고는 플랫폼 직접 지원(directApply: true)이어야 합니다"
        );
    }

    /// 인크루트 실측 상세 HTML 덤프(`fixtures/detail_incruit_sample.html`)의 EUC-KR 디코딩, 기술스택 및 폴백 방어를 검증합니다.
    #[test]
    fn incruit_detail_fixture_parses_metadata_and_handles_iframe_safely() {
        let bytes = include_bytes!("../../../fixtures/detail_incruit_sample.html");
        let parsed = parse_incruit_detail_bytes(bytes);

        assert!(
            parsed.tech_tags.contains(&"Python".to_string()),
            "인크루트 상세 페이지에서 Python 기술 스택이 검출되어야 합니다: {:?}",
            parsed.tech_tags
        );
        assert!(
            parsed.main_tasks.is_some() || parsed.qualifications.is_some(),
            "인크루트 상세 페이지에서 업무 또는 자격요건 요약이 추출되어야 합니다"
        );
    }

    /// 본문 텍스트 없이 이미지 태그만 있는 통이미지 공고 주입 시 `is_fallback = true`와 빈 `tech_tags`를 반환하는지 검증합니다.
    #[test]
    fn image_only_detail_sets_fallback_and_empty_tech_tags() {
        let image_only_html = r#"
        <html><body>
            <div class="user_content">
                <img src="https://cdn.example.com/recruit_poster_1.png" alt="채용공고" />
                <img src="https://cdn.example.com/recruit_poster_2.png" alt="상세요강" />
            </div>
        </body></html>
        "#;

        let parsed = parse_saramin_detail_html(image_only_html);
        assert!(parsed.is_fallback, "통이미지 공고는 is_fallback = true여야 합니다");
        assert!(
            parsed.tech_tags.is_empty(),
            "통이미지 공고는 빈 tech_tags를 반환해야 합니다"
        );
    }

    /// 빈 문자열 및 깨진 HTML 입력 시 패닉 없이 기본 `JobDetailParsed` 구조체를 반환하는지 검증합니다.
    #[test]
    fn empty_and_broken_detail_html_return_default_without_panic() {
        assert_eq!(parse_saramin_detail_html(""), JobDetailParsed::default());
        assert_eq!(parse_jobkorea_detail_html("   "), JobDetailParsed::default());
        assert_eq!(parse_incruit_detail_html(""), JobDetailParsed::default());
        assert_eq!(parse_incruit_detail_bytes(b""), JobDetailParsed::default());

        let broken = "<div><span>깨진 HTML<<";
        let broken_parsed = parse_jobkorea_detail_html(broken);
        assert_eq!(broken_parsed.is_remote, 0);
        assert!(broken_parsed.tech_tags.is_empty());
        assert_eq!(broken_parsed.main_tasks, None);
    }

    /// 사람인 외곽 페이지의 `"title_ner"` 및 하단 추천 공고 영역 기술스택이 본문 외 스캔으로 혼입되지 않는지 검증합니다.
    #[test]
    fn saramin_detail_ignores_recommended_jobs_outside_body_container() {
        let html = r#"
        <html><body>
            <div class="user_content">프론트엔드 React TypeScript 서비스 개발자 모집 (상세 요강 본문 50자 이상 테스트)</div>
            <div class="recommend_jobs">
                <script>var data = {"title_ner": "Java Spring Kubernetes Kafka"};</script>
                <p>추천 공고: Java, Spring, Kubernetes, Kafka 백엔드 개발자</p>
            </div>
        </body></html>
        "#;

        let parsed = parse_saramin_detail_html(html);
        assert!(parsed.tech_tags.contains(&"React".to_string()));
        assert!(parsed.tech_tags.contains(&"TypeScript".to_string()));
        assert!(!parsed.tech_tags.contains(&"Java".to_string()));
        assert!(!parsed.tech_tags.contains(&"Kubernetes".to_string()));
    }

    /// 잡코리아 실측 `#detail-content` + `article.view-content` + `ul.view-content-detail-skill` HTML 파싱을 검증합니다.
    #[test]
    fn jobkorea_detail_parses_detail_content_and_skill_list() {
        let html = r#"
        <div class="section-content w-full bg-white" data-sentry-component="HtmlAutoResizeWrapperWidget">
            <div class="flex" id="details-section">
                <table class="w-full"><tbody><tr><td class="detailTable">
                    <div id="detail-content">
                        <article class="view-content view-detail dev-wrap-detailContents">
                            <div class="view-content-detail">
                                <ul class="detail-section">
                                    <li class="detail-article">
                                        <h3 class="title">이런 분들을 찾고 있어요</h3>
                                        <ul class="sentence">
                                            <li>ㆍPython 및 PyTorch 기반 AI 모델에 대한 이해와 개발 경험</li>
                                            <li>ㆍLinux 및 Docker 기반 AI 실행환경 구축 경험</li>
                                        </ul>
                                    </li>
                                    <li class="detail-article">
                                        <h3 class="title">이런 기술이 필요해요</h3>
                                        <ul class="view-content-detail-skill">
                                            <li>Docker</li>
                                            <li>Python</li>
                                            <li>Pytorch</li>
                                            <li>Linux</li>
                                            <li>Cloud</li>
                                        </ul>
                                    </li>
                                </ul>
                            </div>
                        </article>
                    </div>
                </td></tr></tbody></table>
            </div>
        </div>
        "#;

        let parsed = parse_jobkorea_detail_html(html);
        assert!(!parsed.is_fallback);
        assert!(parsed.tech_tags.contains(&"Docker".to_string()));
        assert!(parsed.tech_tags.contains(&"Python".to_string()));
        assert!(parsed.tech_tags.contains(&"Linux".to_string()));
        assert!(parsed.tech_tags.iter().any(|t| t.eq_ignore_ascii_case("PyTorch")));
    }
}

//! 공고 상세 본문에서 재택근무 형태, 기술 스택 키워드, 주요 업무/자격요건/우대사항 요약을 추출하는 도메인 헬퍼 모듈.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;

use crate::helpers::text_cleaner_helper::clean_text;

/// 풀재택 판별 정규식 캐시 (`풀재택`, `전면 재택`, `100% 원격`, `원격근무`).
static FULL_REMOTE_REGEX: OnceLock<Regex> = OnceLock::new();
/// 하이브리드/유연근무 판별 정규식 캐시 (`하이브리드`, `주 1~4일 재택`, `유연근무`, `재택 병행`).
static HYBRID_REMOTE_REGEX: OnceLock<Regex> = OnceLock::new();

/// 매칭 대상 기술 스택 화이트리스트 (`(정규식 패턴, 표준 표기명)`).
const TECH_STACK_SPECS: &[(&str, &str)] = &[
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(rust)(?:$|[^a-zA-Z0-9_가-힣])", "Rust"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(golang|go)(?:$|[^a-zA-Z0-9_가-힣])", "Go"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(python|파이썬)(?:$|[^a-zA-Z0-9_가-힣])", "Python"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(java)(?:$|[^a-zA-Z0-9_가-힣])", "Java"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(kotlin|코틀린)(?:$|[^a-zA-Z0-9_가-힣])", "Kotlin"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(c\+\+|cpp)(?:$|[^a-zA-Z0-9_가-힣])", "C++"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(c#|csharp)(?:$|[^a-zA-Z0-9_가-힣])", "C#"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(\.net|dotnet|asp\.net)(?:$|[^a-zA-Z0-9_가-힣])", ".NET"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(php)(?:$|[^a-zA-Z0-9_가-힣])", "PHP"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(ruby)(?:$|[^a-zA-Z0-9_가-힣])", "Ruby"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(swift)(?:$|[^a-zA-Z0-9_가-힣])", "Swift"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(flutter)(?:$|[^a-zA-Z0-9_가-힣])", "Flutter"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(typescript|타입스크립트)(?:$|[^a-zA-Z0-9_가-힣])", "TypeScript"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(javascript|자바스크립트)(?:$|[^a-zA-Z0-9_가-힣])", "JavaScript"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(react\s*native)(?:$|[^a-zA-Z0-9_가-힣])", "React Native"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(react(?:\.js|js)?|리액트)(?:$|[^a-zA-Z0-9_가-힣])", "React"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(next(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "Next.js"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(vue(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "Vue"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(nuxt(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "Nuxt"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(svelte)(?:$|[^a-zA-Z0-9_가-힣])", "Svelte"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(angular)(?:$|[^a-zA-Z0-9_가-힣])", "Angular"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(vite)(?:$|[^a-zA-Z0-9_가-힣])", "Vite"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(tailwind(?:\s*css)?)(?:$|[^a-zA-Z0-9_가-힣])", "Tailwind CSS"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(jsp)(?:$|[^a-zA-Z0-9_가-힣])", "JSP"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(node(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "Node.js"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(nest(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "NestJS"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(express(?:\.js|js)?)(?:$|[^a-zA-Z0-9_가-힣])", "Express"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(spring(?:\s*boot)?|스프링\s*부트|스프링)(?:$|[^a-zA-Z0-9_가-힣])", "Spring"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(jpa|hibernate)(?:$|[^a-zA-Z0-9_가-힣])", "JPA"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(mybatis)(?:$|[^a-zA-Z0-9_가-힣])", "MyBatis"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(querydsl)(?:$|[^a-zA-Z0-9_가-힣])", "QueryDSL"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(prisma)(?:$|[^a-zA-Z0-9_가-힣])", "Prisma"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(typeorm)(?:$|[^a-zA-Z0-9_가-힣])", "TypeORM"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(fastapi)(?:$|[^a-zA-Z0-9_가-힣])", "FastAPI"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(django)(?:$|[^a-zA-Z0-9_가-힣])", "Django"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(flask)(?:$|[^a-zA-Z0-9_가-힣])", "Flask"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(docker|도커)(?:$|[^a-zA-Z0-9_가-힣])", "Docker"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(kubernetes|k8s|쿠버네티스)(?:$|[^a-zA-Z0-9_가-힣])", "Kubernetes"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(aws)(?:$|[^a-zA-Z0-9_가-힣])", "AWS"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(gcp)(?:$|[^a-zA-Z0-9_가-힣])", "GCP"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(azure)(?:$|[^a-zA-Z0-9_가-힣])", "Azure"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(terraform)(?:$|[^a-zA-Z0-9_가-힣])", "Terraform"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(github\s*actions)(?:$|[^a-zA-Z0-9_가-힣])", "GitHub Actions"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(jenkins)(?:$|[^a-zA-Z0-9_가-힣])", "Jenkins"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(nginx)(?:$|[^a-zA-Z0-9_가-힣])", "Nginx"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(linux|리눅스)(?:$|[^a-zA-Z0-9_가-힣])", "Linux"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(sentry)(?:$|[^a-zA-Z0-9_가-힣])", "Sentry"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(pgvector)(?:$|[^a-zA-Z0-9_가-힣])", "pgvector"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(postgre(?:sql)?|postgres)(?:$|[^a-zA-Z0-9_가-힣])", "PostgreSQL"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(mysql)(?:$|[^a-zA-Z0-9_가-힣])", "MySQL"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(mariadb)(?:$|[^a-zA-Z0-9_가-힣])", "MariaDB"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(oracle|오라클)(?:$|[^a-zA-Z0-9_가-힣])", "Oracle"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(sqlite)(?:$|[^a-zA-Z0-9_가-힣])", "SQLite"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(dynamodb)(?:$|[^a-zA-Z0-9_가-힣])", "DynamoDB"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(redis)(?:$|[^a-zA-Z0-9_가-힣])", "Redis"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(mongodb|mongo)(?:$|[^a-zA-Z0-9_가-힣])", "MongoDB"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(elasticsearch)(?:$|[^a-zA-Z0-9_가-힣])", "Elasticsearch"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(graphql)(?:$|[^a-zA-Z0-9_가-힣])", "GraphQL"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(grpc)(?:$|[^a-zA-Z0-9_가-힣])", "gRPC"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(kafka)(?:$|[^a-zA-Z0-9_가-힣])", "Kafka"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(rabbitmq)(?:$|[^a-zA-Z0-9_가-힣])", "RabbitMQ"),
    (r"(?i)(?:^|[^a-zA-Z0-9_가-힣])(git)(?:$|[^a-zA-Z0-9_가-힣])", "Git"),
];

/// 기술 스택 문자열의 표기 변형(`.js`, 공백, 대소문자, 약어, 한글 별칭)을 표준 비교 키로 정규화합니다.
///
/// - 목적: 회사마다 다르게 적는 기술명(`Spring Boot` vs `Spring`, `NextJS` vs `Next.js`, `Postgres` vs `PostgreSQL`, `K8s` vs `Kubernetes` 등)이 매칭 점수 계산에서 누락되지 않도록 통일합니다.
/// - 입력/인자: `raw` - 원시 기술 스택 문자열 슬라이스
/// - 반환값: 정규화된 소문자 표준 키(`String`)
/// - 에러: 없음
pub fn canonicalize_tech_tag(raw: &str) -> String {
    let trimmed = raw.trim().to_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }

    let compact: String = trimmed
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '.' && *ch != '-' && *ch != '_')
        .collect();

    match compact.as_str() {
        "golang" | "go" => "go".to_string(),
        "python" | "파이썬" => "python".to_string(),
        "kotlin" | "코틀린" => "kotlin".to_string(),
        "cplusplus" | "cpp" | "c++" => "c++".to_string(),
        "csharp" | "c#" => "c#".to_string(),
        "dotnet" | "net" | "aspnet" => ".net".to_string(),
        "ts" | "typescript" | "타입스크립트" => "typescript".to_string(),
        "js" | "javascript" | "자바스크립트" => "javascript".to_string(),
        "reactnative" | "rn" => "react native".to_string(),
        "react" | "reactjs" | "리액트" => "react".to_string(),
        "next" | "nextjs" => "next.js".to_string(),
        "vue" | "vuejs" => "vue".to_string(),
        "nuxt" | "nuxtjs" => "nuxt".to_string(),
        "tailwind" | "tailwindcss" => "tailwind css".to_string(),
        "node" | "nodejs" => "node.js".to_string(),
        "nest" | "nestjs" => "nestjs".to_string(),
        "express" | "expressjs" => "express".to_string(),
        "spring" | "springboot" | "스프링" | "스프링부트" => "spring".to_string(),
        "jpa" | "hibernate" => "jpa".to_string(),
        "docker" | "도커" => "docker".to_string(),
        "kubernetes" | "k8s" | "쿠버네티스" => "kubernetes".to_string(),
        "postgres" | "postgresql" => "postgresql".to_string(),
        "mongo" | "mongodb" => "mongodb".to_string(),
        "oracle" | "오라클" => "oracle".to_string(),
        "linux" | "리눅스" => "linux".to_string(),
        _ => trimmed,
    }
}

/// 컴파일된 기술 스택 정규식 목록 캐시.
static TECH_STACK_REGEXES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();

/// 공고 본문 텍스트에서 재택근무 형태(`0`: 일반출근, `1`: 하이브리드, `2`: 풀재택)를 판별합니다.
///
/// - 목적: 풀재택 및 원격근무, 하이브리드/유연근무 키워드를 정규식으로 판별해 DB `is_remote` 컬럼 값으로 변환합니다.
/// - 입력/인자: `text` - 공고 상세 본문 문자열
/// - 반환값: `2`(풀재택), `1`(하이브리드/유연), `0`(일반출근)
/// - 에러: 없음
pub fn detect_remote_type(text: &str) -> i32 {
    if text.trim().is_empty() {
        return 0;
    }

    let full_re = FULL_REMOTE_REGEX.get_or_init(|| {
        Regex::new(r"(풀\s*재택|전면\s*재택|100%\s*원격|원격\s*근무)")
            .expect("풀재택 정규식 컴파일에 실패했습니다")
    });
    if full_re.is_match(text) {
        return 2;
    }

    let hybrid_re = HYBRID_REMOTE_REGEX.get_or_init(|| {
        Regex::new(r"(하이브리드|주\s*[1-4]\s*일\s*재택|유연\s*근무|재택\s*병행)")
            .expect("하이브리드 정규식 컴파일에 실패했습니다")
    });
    if hybrid_re.is_match(text) {
        return 1;
    }

    0
}

/// 공고 본문 텍스트에서 화이트리스트 기반 기술 스택 키워드를 중복 없이 추출합니다.
///
/// - 목적: `'Go'`가 한글 `'하고'`/`'보고'` 등에 오탐되지 않도록 영문·숫자·한글 경계를 엄격히 검사하여 표준 기술 스택 목록을 반환합니다.
/// - 입력/인자: `text` - 공고 상세 본문 문자열
/// - 반환값: 중복 제거된 표준 기술 스택 문자열 벡터 (`Vec<String>`)
/// - 에러: 없음
pub fn extract_tech_tags(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }

    let compiled = TECH_STACK_REGEXES.get_or_init(|| {
        TECH_STACK_SPECS
            .iter()
            .map(|(pattern, label)| {
                (
                    Regex::new(pattern).expect("기술 스택 정규식 컴파일에 실패했습니다"),
                    *label,
                )
            })
            .collect()
    });

    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for (regex, canonical) in compiled {
        if regex.is_match(text) && seen.insert(*canonical) {
            tags.push((*canonical).to_string());
        }
    }

    tags
}

/// 줄 앞의 불릿 기호(`•`, `-`, `*`)나 번호를 정제해 읽기 좋은 단일 항목 문자열로 반환합니다.
///
/// - 목적: 섹션 요약 생성 시 불릿 기호와 불필요한 공백을 일관되게 정리합니다.
/// - 입력/인자: `line` - 섹션 본문의 단일 줄 문자열
/// - 반환값: 정제된 불릿 라인 문자열 (빈 줄이면 빈 문자열)
/// - 에러: 없음
fn normalize_bullet_line(line: &str) -> String {
    let trimmed = clean_text(line);
    trimmed
        .trim_start_matches(['•', '-', '*', '·', '▪', '▸'])
        .trim()
        .to_string()
}

/// 공고 본문 텍스트에서 주요 업무, 자격 요건, 우대 사항 섹션별 최대 4줄 요약을 추출합니다.
///
/// - 목적: 상세 페이지 본문에서 핵심 3개 섹션(`main_tasks`, `qualifications`, `preferred_skills`)의 불릿 포인트를 구조화해 추출합니다.
/// - 입력/인자: `text` - 줄바꿈이 유지된 공고 본문 문자열
/// - 반환값: `(main_tasks, qualifications, preferred_skills)` 튜플
/// - 에러: 없음
pub fn extract_section_summaries(
    text: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SectionKind {
        MainTasks,
        Qualifications,
        PreferredSkills,
    }

    let mut current: Option<SectionKind> = None;
    let mut main_lines: Vec<String> = Vec::new();
    let mut qual_lines: Vec<String> = Vec::new();
    let mut pref_lines: Vec<String> = Vec::new();

    for raw_line in text.lines() {
        let cleaned = clean_text(raw_line);
        if cleaned.is_empty() {
            continue;
        }
        let compact = cleaned.replace(' ', "");
        let is_short_header = compact.chars().count() <= 30;

        if is_short_header
            && [
                "주요업무",
                "담당업무",
                "업무내용",
                "하는일",
                "직무소개",
                "모집부문",
                "이런일을",
                "합류하시면",
            ]
            .iter()
            .any(|kw| compact.contains(kw))
        {
            current = Some(SectionKind::MainTasks);
            continue;
        }
        if is_short_header
            && [
                "자격요건",
                "지원자격",
                "필수요건",
                "필수조건",
                "자격조건",
                "지원조건",
                "이런분을",
                "필수역량",
            ]
            .iter()
            .any(|kw| compact.contains(kw))
        {
            current = Some(SectionKind::Qualifications);
            continue;
        }
        if is_short_header
            && [
                "우대사항",
                "우대조건",
                "우대요건",
                "우대경험",
                "가산점",
                "우대역량",
                "이런분이면",
            ]
            .iter()
            .any(|kw| compact.contains(kw))
        {
            current = Some(SectionKind::PreferredSkills);
            continue;
        }
        // 다른 대섹션 헤더(복지/근무환경/전형절차 등)를 만나면 현재 섹션 수집을 중단합니다.
        if is_short_header
            && [
                "복리후생",
                "혜택및복지",
                "근무환경",
                "근무조건",
                "전형절차",
                "채용절차",
                "제출서류",
                "지원방법",
                "유의사항",
            ]
            .iter()
            .any(|kw| compact.contains(kw))
        {
            current = None;
            continue;
        }

        let bullet = normalize_bullet_line(&cleaned);
        if bullet.is_empty() {
            continue;
        }

        match current {
            Some(SectionKind::MainTasks) if main_lines.len() < 4 => main_lines.push(bullet),
            Some(SectionKind::Qualifications) if qual_lines.len() < 4 => qual_lines.push(bullet),
            Some(SectionKind::PreferredSkills) if pref_lines.len() < 4 => pref_lines.push(bullet),
            _ => {}
        }
    }

    let to_opt = |lines: Vec<String>| {
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    };

    (to_opt(main_lines), to_opt(qual_lines), to_opt(pref_lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기술 스택 화이트리스트 매칭 시 한글 오탐('하고')이 차단되고 대소문자 무관 중복 제거가 동작하는지 검증합니다.
    #[test]
    fn extract_tech_tags_avoids_korean_false_positives_and_deduplicates() {
        let text = "백엔드 시스템을 설계하고 운영합니다. python, Python, TypeScript, Node.js, PostgreSQL, Docker 경험을 우대합니다.";
        let tags = extract_tech_tags(text);

        assert!(!tags.contains(&"Go".to_string()), "'하고'가 Go로 오탐되면 안 됩니다");
        assert_eq!(
            tags,
            vec!["Python", "TypeScript", "Node.js", "Docker", "PostgreSQL"]
        );

        let with_go = extract_tech_tags("Go / Rust 기반 마이크로서비스 개발");
        assert_eq!(with_go, vec!["Rust", "Go"]);
    }

    /// 재택근무 판별 규칙(풀재택=2, 하이브리드=1, 일반출근=0)을 검증합니다.
    #[test]
    fn detect_remote_type_classifies_full_hybrid_and_onsite() {
        assert_eq!(detect_remote_type("100% 원격근무 및 풀재택 가능"), 2);
        assert_eq!(detect_remote_type("주 2일 재택근무 하이브리드 운영"), 1);
        assert_eq!(detect_remote_type("서울 강남구 본사 출근"), 0);
        assert_eq!(detect_remote_type(""), 0);
    }

    /// 주요 업무, 자격 요건, 우대 사항 섹션별 최대 4줄 불릿 요약을 검증합니다.
    #[test]
    fn extract_section_summaries_collects_up_to_four_bullets_per_section() {
        let body = "\
[담당업무]
- Rust 백엔드 API 개발
- SQLite 성능 최적화
• 크롤링 파이프라인 구축
* 장애 대응 및 모니터링
- 5번째 줄은 제외되어야 함

[자격요건]
1. 관련 경력 1년 이상 또는 신입

[우대사항]
- Docker 및 Kubernetes 경험
";
        let (main_tasks, qualifications, preferred_skills) = extract_section_summaries(body);
        assert_eq!(
            main_tasks.as_deref(),
            Some("Rust 백엔드 API 개발\nSQLite 성능 최적화\n크롤링 파이프라인 구축\n장애 대응 및 모니터링")
        );
        assert_eq!(
            qualifications.as_deref(),
            Some("1. 관련 경력 1년 이상 또는 신입")
        );
        assert_eq!(
            preferred_skills.as_deref(),
            Some("Docker 및 Kubernetes 경험")
        );
    }

    /// 자유 형식 한글 섹션 헤더(대괄호 없음, 별칭 표현)와 복지/전형 종료 헤더 처리를 검증합니다.
    #[test]
    fn extract_section_summaries_handles_free_form_korean_headers() {
        let body = "\
합류하시면 이런 일을 해요
- 채용 공고 파서 고도화

이런 분을 찾아요
- Rust 및 비동기 네트워크 이해

이런 분이면 더 좋아요
- SQLite FTS/인덱스 튜닝 경험

혜택 및 복지
- 자율 출퇴근 및 식대 지원
";
        let (main_tasks, qualifications, preferred_skills) = extract_section_summaries(body);
        assert_eq!(main_tasks.as_deref(), Some("채용 공고 파서 고도화"));
        assert_eq!(
            qualifications.as_deref(),
            Some("Rust 및 비동기 네트워크 이해")
        );
        assert_eq!(
            preferred_skills.as_deref(),
            Some("SQLite FTS/인덱스 튜닝 경험")
        );
    }
}

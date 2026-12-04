//! 도메인 공통 보조 함수(문자열 정제, 날짜 변환, 기술 스택 추출 등)를 제공하는 헬퍼 계층 모듈.

/// 크롤링 원시 텍스트 정제 및 지원자 수 추출 헬퍼 모듈.
pub mod text_cleaner_helper;

/// 공고 상세 본문 내 재택근무 판별, 기술 스택 정규식 추출, 섹션 요약 헬퍼 모듈.
pub mod tech_stack_helper;

/// 3사 채용 플랫폼 검색 URL 및 Form-Data 페이로드 조립 헬퍼 모듈.
pub mod query_builder_helper;

/// 3사(사람인·잡코리아·인크루트) 지역 코드 매핑 사전 로드 및 선호 지역 정규화 헬퍼 모듈.
pub mod location_helper;

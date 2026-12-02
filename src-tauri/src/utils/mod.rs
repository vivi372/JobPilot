//! 공통 유틸리티 계층 모듈(`db_initializer`, `error_util`, `trace_util`) 집약 선언.

/// SQLite DDL 스키마 마이그레이션 및 PRAGMA 초기화 유틸리티 모듈.
pub mod db_initializer;
/// 도메인/UX 태그 기반 공통 에러 코드 빌더 및 직렬화 유틸리티 모듈.
pub mod error_util;
/// `x-trace-id` 발급, 정규화 및 `tracing` 로깅 포맷터 유틸리티 모듈.
pub mod trace_util;

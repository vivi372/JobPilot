//! 브라우저 입사지원 세션 연동을 위한 인메모리 활성 공고(`ActiveJobSession`) 관리 서비스 모듈.

use std::sync::Arc;

use tokio::sync::RwLock;

use crate::models::ActiveJobSession;

/// 스레드 안전한 인메모리 Active Job 세션 관리자.
///
/// - 목적: Tauri 데스크톱 앱과 로컬 Axum HTTP 서버가 현재 지원 진행 중인 공고 세션을 비동기 경합 없이 공유하도록 합니다.
#[derive(Debug, Clone, Default)]
pub struct SessionService {
    /// 현재 활성화된 지원 공고 세션(`None`이면 비활성 상태).
    active_job: Arc<RwLock<Option<ActiveJobSession>>>,
}

impl SessionService {
    /// 비어 있는 인메모리 활성 공고 세션 관리자를 생성합니다.
    ///
    /// - 목적: 애플리케이션 시작 시 활성 세션이 없는 초기 상태로 `SessionService`를 구성합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `SessionService` 인스턴스
    /// - 에러: 없음
    pub fn new() -> Self {
        Self {
            active_job: Arc::new(RwLock::new(None)),
        }
    }

    /// 현재 지원 중인 활성 공고 세션을 등록(덮어쓰기)합니다.
    ///
    /// - 목적: 데스크톱 공고 카드에서 [공고 열기 & 지원] 실행 시 브라우저 유저스크립트가 조회할 대상 공고 및 매칭 이력서 정보를 저장합니다.
    /// - 입력/인자: `session` - 등록할 `ActiveJobSession` 값(`has_active_job`은 내부에서 `true`로 강제 설정)
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    #[allow(dead_code)] // Task 08 Tauri IPC 커맨드 연결 전 비테스트 바이너리 빌드 dead_code 경고 방지
    #[tracing::instrument(skip(self), fields(job_id = ?session.job_id, platform = ?session.platform))]
    pub async fn set_active_job(&self, mut session: ActiveJobSession) {
        session.has_active_job = true;
        let mut guard = self.active_job.write().await;
        *guard = Some(session);
        tracing::info!("활성 지원 공고 세션을 등록했습니다.");
    }

    /// 현재 등록된 활성 공고 세션을 조회합니다.
    ///
    /// - 목적: 등록된 세션이 있으면 복제해 반환하고, 없으면 `ActiveJobSession::empty()`(`has_active_job: false`)를 반환합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 현재 활성 세션 또는 빈 `ActiveJobSession`
    /// - 에러: 없음
    #[tracing::instrument(skip(self))]
    pub async fn get_active_job(&self) -> ActiveJobSession {
        let guard = self.active_job.read().await;
        guard.clone().unwrap_or_else(ActiveJobSession::empty)
    }

    /// 현재 활성 공고 세션을 초기화(제거)합니다.
    ///
    /// - 목적: 입사지원 완료 통지(`POST /api/applied`) 또는 세션 취소 시 `RwLock` 내부 값을 `None`으로 되돌립니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    #[tracing::instrument(skip(self))]
    pub async fn clear_active_job(&self) {
        let mut guard = self.active_job.write().await;
        *guard = None;
        tracing::info!("활성 지원 공고 세션을 초기화했습니다.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 초기 상태의 `SessionService`가 `has_active_job: false` 및 모두 `None`인 빈 세션을 반환하는지 검증합니다.
    ///
    /// - 목적: 세션 등록 전 기본 조회 응답 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_session_service_initial_empty_state() {
        let service = SessionService::new();
        let active = service.get_active_job().await;

        assert!(!active.has_active_job);
        assert_eq!(active.job_id, None);
        assert_eq!(active.platform, None);
        assert_eq!(active.external_id, None);
        assert_eq!(active.company_name, None);
        assert_eq!(active.target_resume_title, None);
        assert_eq!(active.portfolio_url, None);
    }

    /// `set_active_job`과 `clear_active_job` 호출 시 세션 상태가 정확히 등록 및 초기화되는지 검증합니다.
    ///
    /// - 목적: 호출자가 `has_active_job: false`를 전달하더라도 `set_active_job`이 `true`로 정규화해 저장하고, `clear_active_job`이 `false`/모두 `None`으로 복구함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_session_service_set_get_and_clear_lifecycle() {
        let service = SessionService::new();
        let input = ActiveJobSession {
            has_active_job: false, // set_active_job 내부에서 true로 보장되어야 함
            job_id: Some(101),
            platform: Some("SARAMIN".to_string()),
            external_id: Some("55706180".to_string()),
            company_name: Some("잡파일럿 주식회사".to_string()),
            target_resume_title: Some("백엔드 엔지니어 이력서".to_string()),
            portfolio_url: Some("https://github.com/jobpilot".to_string()),
        };

        service.set_active_job(input).await;
        let fetched = service.get_active_job().await;
        assert!(fetched.has_active_job);
        assert_eq!(fetched.job_id, Some(101));
        assert_eq!(fetched.platform.as_deref(), Some("SARAMIN"));
        assert_eq!(fetched.external_id.as_deref(), Some("55706180"));
        assert_eq!(fetched.company_name.as_deref(), Some("잡파일럿 주식회사"));
        assert_eq!(
            fetched.target_resume_title.as_deref(),
            Some("백엔드 엔지니어 이력서")
        );
        assert_eq!(
            fetched.portfolio_url.as_deref(),
            Some("https://github.com/jobpilot")
        );

        service.clear_active_job().await;
        let cleared = service.get_active_job().await;
        assert_eq!(cleared, ActiveJobSession::empty());
    }

    /// 복수의 비동기 Tokio 태스크가 동시에 `SessionService`를 읽고 써도 데이터 손상이나 교착 없이 동작하는지 검증합니다.
    ///
    /// - 목적: `Arc<tokio::sync::RwLock<Option<ActiveJobSession>>>` 기반 동시성 안전성을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 태스크 조인 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_session_service_concurrent_read_write_safety() {
        let service = SessionService::new();

        let writer_service = service.clone();
        let reader_service_a = service.clone();
        let reader_service_b = service.clone();

        let ((), read_a, read_b) = tokio::join!(
            async move {
                for idx in 1..=20 {
                    writer_service
                        .set_active_job(ActiveJobSession {
                            has_active_job: true,
                            job_id: Some(idx),
                            platform: Some("JOBKOREA".to_string()),
                            external_id: Some(format!("4890{idx}")),
                            company_name: Some(format!("테스트 기업 {idx}")),
                            target_resume_title: Some("공통 이력서".to_string()),
                            portfolio_url: None,
                        })
                        .await;
                    tokio::task::yield_now().await;
                }
            },
            async move {
                let mut observed = Vec::with_capacity(20);
                for _ in 0..20 {
                    observed.push(reader_service_a.get_active_job().await);
                    tokio::task::yield_now().await;
                }
                observed
            },
            async move {
                let mut observed = Vec::with_capacity(20);
                for _ in 0..20 {
                    observed.push(reader_service_b.get_active_job().await);
                    tokio::task::yield_now().await;
                }
                observed
            }
        );

        assert_eq!(read_a.len(), 20);
        assert_eq!(read_b.len(), 20);

        // 모든 쓰기가 끝난 뒤 최종 상태는 마지막 등록 세션이거나 일관된 활성 세션이어야 합니다.
        let final_session = service.get_active_job().await;
        assert!(final_session.has_active_job);
        assert_eq!(final_session.job_id, Some(20));

        service.clear_active_job().await;
        assert!(!service.get_active_job().await.has_active_job);
    }
}

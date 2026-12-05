import { ArrowLeft, Briefcase, CheckCircle2, RefreshCw, Settings } from "lucide-react";

/**
 * 공고 피드 빈 상태(`EmptyState`) 컴포넌트 속성 인터페이스.
 */
export interface EmptyStateProps {
  /** 등록된 직무 프로필 존재 여부 */
  hasProfile: boolean;
  /** 지원한 공고만 보기 필터 활성화 여부 */
  onlyApplied?: boolean;
  /** 설정 드로어를 여는 콜백 (`!hasProfile`일 때 CTA 버튼 연결) */
  onOpenSettings?: () => void;
  /** 공고 크롤링 및 RRF 랭킹을 트리거하는 콜백 (`hasProfile`일 때 CTA 버튼 연결) */
  onTriggerCrawl?: () => void;
  /** 지원한 공고만 보기 해제 후 전체 공고 보기로 복귀하는 콜백 */
  onShowAllJobs?: () => void;
  /** 공고 조회 또는 크롤링 진행 중 여부 */
  isLoading?: boolean;
}

/**
 * 직무 프로필 미등록 상태 또는 필터 조건에 일치하는 공고가 0건일 때 안내 문구와 행동 유도 버튼을 표시하는 컴포넌트.
 */
export function EmptyState({
  hasProfile,
  onlyApplied = false,
  onOpenSettings,
  onTriggerCrawl,
  onShowAllJobs,
  isLoading = false,
}: EmptyStateProps) {
  // 프로필이 전혀 없는 초기 상태라면 공고 수집 대신 프로필 등록을 최우선 안내한다.
  if (!hasProfile) {
    return (
      <div className="bg-[#0E182A] border border-[#1B2D4A] rounded-2xl p-10 sm:p-12 text-center">
        <div className="w-12 h-12 rounded-2xl bg-[#13223B] border border-[#223B61] flex items-center justify-center mx-auto mb-3 text-[#00D2FF]">
          <Briefcase className="w-6 h-6" aria-hidden="true" />
        </div>
        <h3 className="text-sm font-bold text-white">
          등록된 직무 프로필이 없습니다
        </h3>
        <p className="text-xs text-[#7D97BA] mt-1.5 max-w-md mx-auto leading-relaxed">
          희망 직무명, 다중 검색어, 보유 기술 스택을 등록하면 3개 채용 사이트에서
          맞춤형 공고를 수집하고 RRF 점수로 자동 정렬해 드립니다.
        </p>
        <div className="mt-5 flex justify-center">
          <button
            type="button"
            onClick={onOpenSettings}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-gradient-to-r from-[#0095D9] to-[#00B8F0] hover:from-[#00A6ED] hover:to-[#18CCFF] text-[#04101E] text-xs font-bold shadow-md shadow-[#00B8F0]/20 transition-all"
          >
            <Settings className="w-3.5 h-3.5" aria-hidden="true" />
            <span>설정에서 직무 프로필 등록</span>
          </button>
        </div>
      </div>
    );
  }

  // 지원한 공고만 보기 필터가 켜져 있으나 지원 완료 이력이 없는 경우 전용 안내를 표시한다.
  if (onlyApplied) {
    return (
      <div className="bg-[#0E182A] border border-[#1B2D4A] rounded-2xl p-10 sm:p-12 text-center">
        <div className="w-12 h-12 rounded-2xl bg-emerald-500/10 border border-emerald-400/25 flex items-center justify-center mx-auto mb-3 text-emerald-400">
          <CheckCircle2 className="w-6 h-6" aria-hidden="true" />
        </div>
        <h3 className="text-sm font-bold text-white">
          아직 지원한 공고가 없습니다
        </h3>
        <p className="text-xs text-[#7D97BA] mt-1.5 max-w-md mx-auto leading-relaxed">
          선택한 직무에서 지원 완료로 기록된 공고가 없습니다. 전체 공고 목록으로
          돌아가 공고에 지원해 보세요.
        </p>
        {onShowAllJobs && (
          <div className="mt-5 flex justify-center">
            <button
              type="button"
              onClick={onShowAllJobs}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[#13223B] hover:bg-[#1B3155] border border-[#243E66] text-slate-200 text-xs font-semibold transition-all"
            >
              <ArrowLeft className="w-3.5 h-3.5 text-[#00D2FF]" aria-hidden="true" />
              <span>전체 공고 보기로 돌아가기</span>
            </button>
          </div>
        )}
      </div>
    );
  }

  // 프로필은 존재하지만 현재 필터에 맞는 공고가 없을 때 필터 조정 및 수집 시작을 안내한다.
  return (
    <div className="bg-[#0E182A] border border-[#1B2D4A] rounded-2xl p-10 sm:p-12 text-center">
      <div className="w-12 h-12 rounded-2xl bg-[#13223B] border border-[#223B61] flex items-center justify-center mx-auto mb-3 text-[#00D2FF]">
        <Briefcase className="w-6 h-6" aria-hidden="true" />
      </div>
      <h3 className="text-sm font-bold text-white">표시할 공고가 없습니다</h3>
      <p className="text-xs text-[#7D97BA] mt-1.5 max-w-md mx-auto leading-relaxed">
        상단 플랫폼·지원완료 필터를 변경하거나 아래 버튼을 눌러 다중 검색어 기반
        신규 공고 수집을 실행해 보세요.
      </p>
      <div className="mt-5 flex justify-center">
        <button
          type="button"
          onClick={onTriggerCrawl}
          disabled={isLoading}
          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-gradient-to-r from-[#0095D9] to-[#00B8F0] hover:from-[#00A6ED] hover:to-[#18CCFF] disabled:opacity-60 disabled:cursor-not-allowed text-[#04101E] text-xs font-bold shadow-md shadow-[#00B8F0]/20 transition-all"
        >
          <RefreshCw
            className={`w-3.5 h-3.5 ${isLoading ? "animate-spin" : ""}`}
            aria-hidden="true"
          />
          <span>{isLoading ? "RRF 랭킹 중..." : "새로고침 / 수집 시작"}</span>
        </button>
      </div>
    </div>
  );
}

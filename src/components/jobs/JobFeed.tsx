import { useState } from "react";
import { RefreshCw, RotateCcw } from "lucide-react";
import type { JobPostingCard, JobProfile } from "../../types";
import { EmptyState } from "../common/EmptyState";
import { JobCard } from "./JobCard";

/**
 * 채용 공고 피드 컴포넌트(`JobFeed`)의 입력 Props 인터페이스.
 */
export interface JobFeedProps {
  /** 필터링 및 정렬이 완료된 공고 목록 */
  jobs: JobPostingCard[];
  /** 등록된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 현재 활성화된 직무 프로필 (없으면 null) */
  activeProfile: JobProfile | null;
  /** 현재 지원 세션에 등록된 활성 공고 ID (없으면 null) */
  activeJobId: number | null;
  /** 시스템 설정의 기피 키워드 블랙리스트 */
  blacklistKeywords: string[];
  /** 공고 조회 또는 크롤링 진행 중 여부 */
  isLoading: boolean;
  /** 직무 프로필이 1개 이상 등록되어 있는지 여부 */
  hasProfiles: boolean;
  /** 지원한 공고만 보기 필터 활성화 여부 */
  onlyApplied?: boolean;
  /** [패스] 버튼 클릭 시 호출되는 콜백 */
  onPassJob: (job: JobPostingCard) => void;
  /** [공고 열기 & 지원] 버튼 클릭 시 호출되는 콜백 */
  onOpenForApply: (jobId: number) => void;
  /** 빈 상태에서 설정 드로어 열기를 요청하는 콜백 */
  onOpenSettings: () => void;
  /** 빈 상태에서 공고 수집 시작을 요청하는 콜백 */
  onTriggerCrawl: () => void;
  /** 미지원(NEW, VIEWED) 공고를 비우고 새로 수집을 요청하는 콜백 */
  onClearNewAndTriggerCrawl?: () => void;
  /** 지원한 공고만 보기 해제 후 전체 공고 보기로 복귀하는 콜백 */
  onShowAllJobs?: () => void;
}

/**
 * 중앙 채용 공고 피드 영역을 담당하는 도메인 컨테이너 컴포넌트.
 * - 로딩 스켈레톤(초기 조회/수집 중), 빈 상태(`EmptyState`), 상단 요약 상태 바 및 `JobCard` 목록을 상태에 따라 분기 렌더링한다.
 * - 현재 펼쳐진 공고 카드 ID(`expandedJobId`)를 로컬 상태로 관리하여 한 번에 하나의 아코디언만 열리도록 제어한다.
 */
export function JobFeed({
  jobs,
  profiles,
  activeProfile,
  activeJobId,
  blacklistKeywords,
  isLoading,
  hasProfiles,
  onlyApplied = false,
  onPassJob,
  onOpenForApply,
  onOpenSettings,
  onTriggerCrawl,
  onClearNewAndTriggerCrawl,
  onShowAllJobs,
}: JobFeedProps) {
  const [expandedJobId, setExpandedJobId] = useState<number | null>(null);

  // 동일 카드 재클릭 시 접고, 다른 카드 클릭 시 해당 카드 아코디언을 펼침
  const handleToggleExpand = (jobId: number) => {
    setExpandedJobId((prev) => (prev === jobId ? null : jobId));
  };

  // 초기 로딩 중이면서 아직 표시할 공고가 없는 경우 3개의 접근성 스켈레톤 카드 노출
  if (isLoading && jobs.length === 0) {
    return (
      <div
        data-testid="job-feed-loading"
        aria-busy="true"
        aria-label="채용 공고 목록을 불러오는 중입니다"
        className="space-y-3"
      >
        {[0, 1, 2].map((index) => (
          <div
            key={index}
            className="rounded-2xl border border-[#1A2C49] bg-[#0E182A] p-4 sm:p-5 animate-pulse space-y-3"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <div className="h-5 w-16 rounded-lg bg-[#162742]" />
                <div className="h-5 w-20 rounded-lg bg-[#162742]" />
                <div className="h-5 w-14 rounded-md bg-[#162742]" />
              </div>
              <div className="h-4 w-16 rounded bg-[#162742]" />
            </div>
            <div className="h-5 w-3/4 rounded bg-[#162742]" />
            <div className="flex items-center justify-between gap-2 pt-1">
              <div className="flex items-center gap-1.5">
                <div className="h-5 w-14 rounded-md bg-[#162742]" />
                <div className="h-5 w-14 rounded-md bg-[#162742]" />
                <div className="h-5 w-14 rounded-md bg-[#162742]" />
              </div>
              <div className="flex items-center gap-2">
                <div className="h-7 w-14 rounded-xl bg-[#162742]" />
                <div className="h-7 w-28 rounded-xl bg-[#162742]" />
              </div>
            </div>
          </div>
        ))}
      </div>
    );
  }

  // 로딩이 완료되었으나 조건에 맞는 공고가 없을 때 빈 상태 가이드 컴포넌트 노출
  if (!isLoading && jobs.length === 0) {
    return (
      <EmptyState
        hasProfile={hasProfiles}
        onlyApplied={onlyApplied}
        onOpenSettings={onOpenSettings}
        onTriggerCrawl={onTriggerCrawl}
        onShowAllJobs={onShowAllJobs}
        isLoading={isLoading}
      />
    );
  }

  return (
    <div>
      {/* 상단 요약 상태 바 */}
      <div className="flex items-center justify-between text-xs text-[#7D97BA] mb-4 px-1">
        <div className="flex items-center gap-2">
          <span>
            필터링된 공고{" "}
            <strong className="jp-mono text-white font-bold">
              {jobs.length}건
            </strong>
          </span>
          <span className="text-[#1F3454]">|</span>
          <span className="hidden sm:inline">
            카드를 클릭하면 공고 요약 및 자동 매핑 이력서를 확인할 수 있습니다.
          </span>
        </div>

        <div className="flex items-center gap-3 text-[11px]">
          <span className="flex items-center gap-1.5">
            <span className="w-2 h-2 rounded-full bg-[#00D2FF]" />
            <span>열람함</span>
          </span>
          <span className="flex items-center gap-1.5">
            <span className="w-2 h-2 rounded-full bg-emerald-400" />
            <span>지원 완료</span>
          </span>
          {onClearNewAndTriggerCrawl && (
            <button
              type="button"
              onClick={onClearNewAndTriggerCrawl}
              disabled={isLoading || activeProfile === null}
              title="현재 직무의 미지원(미열람·열람) 공고를 비우고 최신 공고로 다시 수집합니다 (지원한 공고·패스는 유지)"
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[#0A1324] hover:bg-[#13223B] border border-[#1E3356] hover:border-[#FF9119]/45 disabled:opacity-60 disabled:cursor-not-allowed text-[#C5D5EC] hover:text-[#FFB85C] text-xs font-semibold transition-all whitespace-nowrap"
            >
              <RotateCcw className="w-3.5 h-3.5" aria-hidden="true" />
              <span>초기화 후 새로고침</span>
            </button>
          )}
          <button
            type="button"
            onClick={onTriggerCrawl}
            disabled={isLoading || activeProfile === null}
            title={
              activeProfile
                ? `${activeProfile.profile_name} 공고 새로고침`
                : "공고 새로고침"
            }
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-gradient-to-r from-[#0095D9] to-[#00B8F0] hover:from-[#00A6ED] hover:to-[#18CCFF] disabled:opacity-60 disabled:cursor-not-allowed text-[#04101E] text-xs font-bold shadow-md shadow-[#00B8F0]/20 transition-all whitespace-nowrap"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${isLoading ? "animate-spin" : ""}`}
              aria-hidden="true"
            />
            <span>{isLoading ? "RRF 랭킹 중..." : "새로고침"}</span>
          </button>
        </div>
      </div>

      {/* 공고 카드 리스트 */}
      <div className="space-y-3">
        {jobs.map((job) => (
          <JobCard
            key={job.id}
            job={job}
            profiles={profiles}
            activeProfile={activeProfile}
            blacklistKeywords={blacklistKeywords}
            isExpanded={expandedJobId === job.id}
            isActiveApplyJob={activeJobId === job.id}
            onToggleExpand={handleToggleExpand}
            onPassJob={onPassJob}
            onOpenForApply={onOpenForApply}
          />
        ))}
      </div>
    </div>
  );
}

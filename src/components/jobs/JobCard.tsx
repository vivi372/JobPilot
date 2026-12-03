import {
  ChevronDown,
  ChevronUp,
  Clock,
  ExternalLink,
  MapPin,
  Users,
} from "lucide-react";
import type { JobPostingCard, JobProfile } from "../../types";
import {
  formatDeadlineDisplay,
  getDisplayRrfScore,
} from "../../helpers/jobDisplay";
import {
  JobStatusBadge,
  PlatformBadge,
  RemoteWorkBadge,
  RrfScoreBadge,
} from "../common/Badge";
import { JobAccordion } from "./JobAccordion";

/**
 * 개별 채용 공고 카드 컴포넌트(`JobCard`)의 입력 Props 인터페이스.
 */
export interface JobCardProps {
  /** 화면에 렌더링할 채용 공고 DTO */
  job: JobPostingCard;
  /** 전체 직무 프로필 목록 (카드 매핑 및 아코디언 전환용) */
  profiles: JobProfile[];
  /** 현재 상단 탭에서 활성화된 직무 프로필 (없으면 null) */
  activeProfile: JobProfile | null;
  /** 시스템 설정에 등록된 기피 키워드 블랙리스트 */
  blacklistKeywords: string[];
  /** 현재 카드의 아코디언 상세 영역 펼침 여부 */
  isExpanded: boolean;
  /** 현재 브라우저 자동 지원 세션에 등록된 활성 공고 여부 */
  isActiveApplyJob: boolean;
  /** 카드 본문 클릭 시 아코디언 펼침/접힘을 토글하는 콜백 */
  onToggleExpand: (jobId: number) => void;
  /** [패스] 버튼 클릭 시 해당 공고를 패스 상태로 전환하는 콜백 */
  onPassJob: (job: JobPostingCard) => void;
  /** [공고 열기 & 지원] / [공고 다시 열기] 버튼 클릭 시 브라우저 열기를 요청하는 콜백 */
  onOpenForApply: (jobId: number) => void;
}

/**
 * 채용 공고 피드의 개별 카드 컴포넌트.
 * - 접힘 상태에서는 RRF 점수, 플랫폼, 진행 상태, 지원자 수, 마감일, 원격근무 및 기술 스택 일치 여부를 빠르게 스캔할 수 있다.
 * - 펼침 상태(`isExpanded === true`)에서는 하단에 `JobAccordion`을 렌더링한다.
 */
export function JobCard({
  job,
  profiles,
  activeProfile,
  blacklistKeywords,
  isExpanded,
  isActiveApplyJob,
  onToggleExpand,
  onPassJob,
  onOpenForApply,
}: JobCardProps) {
  const isViewed = job.status === "VIEWED";
  const isApplied = job.status === "APPLIED";

  // 공고 상태(NEW / VIEWED / APPLIED)에 따른 카드 테두리 및 배경 시각화 분기
  let cardStateClasses = "bg-[#0E182A] hover:bg-[#121F36] border-[#1A2C49]";
  if (isViewed) {
    cardStateClasses =
      "border-blue-500/50 bg-[#0F1B30] hover:bg-[#13233D] shadow-[0_0_0_1px_rgba(59,130,246,0.16)]";
  } else if (isApplied) {
    cardStateClasses =
      "opacity-60 bg-[#0A111F]/80 border-[#16243D] hover:opacity-90";
  }

  // 공고에 매칭된 직무 프로필 탐색 (미지정 시 현재 활성 프로필 또는 첫 번째 프로필 폴백)
  const assignedProfile =
    profiles.find((profile) => profile.id === job.profile_id) ??
    activeProfile ??
    profiles[0] ??
    null;

  // RRF 표시 점수(0~100) 및 마감일 임박 여부 계산
  const displayScore = getDisplayRrfScore(job);
  const deadlineInfo = formatDeadlineDisplay(job.deadline);

  // 보유 기술 스택 하이라이트 기준 집합: 활성 프로필 기술 태그 우선, 없으면 전체 프로필 합집합 사용
  const referenceTechTags =
    activeProfile?.tech_tags ?? profiles.flatMap((profile) => profile.tech_tags);
  const highlightedSkillSet = new Set(
    referenceTechTags.map((tag) => tag.trim().toLowerCase()).filter(Boolean),
  );

  const trimmedLocation = job.location?.trim() ?? "";

  return (
    <article
      data-job-id={job.id}
      data-job-status={job.status}
      onClick={() => onToggleExpand(job.id)}
      className={`rounded-2xl border transition-all duration-200 cursor-pointer overflow-hidden ${cardStateClasses}`}
    >
      {/* 접힌 상태: 핵심 메타·기술 스택·액션 버튼 영역 */}
      <div className="p-4 sm:p-5">
        {/* 상단 메타 행: RRF 점수 + RRF 상위 + 직무 프로필 + 플랫폼 + 상태 뱃지 | 지원자 수 */}
        <div className="flex flex-wrap items-center justify-between gap-2 mb-2.5">
          <div className="flex flex-wrap items-center gap-2">
            <RrfScoreBadge
              score={displayScore}
              title={`기술 스택 일치도: ${job.match_score}점`}
            />

            {displayScore >= 90 && (
              <span className="inline-flex items-center px-2 py-0.5 rounded-lg text-[11px] font-bold bg-gradient-to-r from-[#FF6A1A]/20 to-[#FFB300]/20 text-[#FFB648] border border-[#FF9E1B]/40">
                RRF 상위
              </span>
            )}

            {assignedProfile && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-xs font-semibold bg-[#152540] text-slate-200 border border-[#233B61]">
                <span>{assignedProfile.profile_name}</span>
                {isExpanded ? (
                  <ChevronUp className="w-3 h-3 text-[#7D97BA]" />
                ) : (
                  <ChevronDown className="w-3 h-3 text-[#7D97BA]" />
                )}
              </span>
            )}

            <PlatformBadge platform={job.platform} />
            <JobStatusBadge status={job.status} />

            {/* 현재 브라우저 확장과 연동 대기 중인 활성 지원 공고 강조 */}
            {isActiveApplyJob && !isApplied && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold bg-[#00D2FF]/15 text-[#63E4FF] border border-[#00D2FF]/35">
                지원 세션 활성
              </span>
            )}
          </div>

          <div className="flex items-center gap-3 text-xs text-[#8AA4C7]">
            <span className="jp-mono inline-flex items-center gap-1 font-medium text-slate-300">
              <Users className="w-3.5 h-3.5 text-[#5D7A9E]" />
              <span>{job.applicants_count}명 지원</span>
            </span>
          </div>
        </div>

        {/* 중단 핵심 행: 회사명 & 공고 제목 | 마감일 */}
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-1.5 mb-3">
          <div className="flex flex-col sm:flex-row sm:items-baseline gap-1 sm:gap-2.5">
            <span className="text-xs font-bold text-[#35D7FF] shrink-0">
              {job.company_name}
            </span>
            <h2 className="text-[15px] sm:text-base font-bold text-white tracking-tight leading-snug">
              {job.title}
            </h2>
          </div>

          <div className="flex items-center gap-1.5 text-xs shrink-0">
            <Clock className="w-3.5 h-3.5 text-[#5D7A9E]" />
            <span
              className={`jp-mono font-semibold ${
                deadlineInfo.isUrgent ? "text-[#FF8C32]" : "text-[#A8BEDB]"
              }`}
            >
              {deadlineInfo.text}
            </span>
          </div>
        </div>

        {/* 하단 태그 및 액션 버튼 행 */}
        <div className="flex flex-col md:flex-row md:items-center justify-between gap-3 pt-1">
          {/* 원격근무 칩 + 근무 지역 칩 + 기술 스택 태그 */}
          <div className="flex flex-wrap items-center gap-1.5">
            <RemoteWorkBadge isRemote={job.is_remote} />

            {trimmedLocation && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium bg-[#13223A] text-[#B7CAE3] border border-[#21375A]">
                <MapPin className="w-2.5 h-2.5 text-[#6F8DB5]" />
                <span>{trimmedLocation}</span>
              </span>
            )}

            {(job.is_remote === 1 || job.is_remote === 2 || trimmedLocation) &&
              job.tech_tags.length > 0 && (
                <span className="text-[#21375A] mx-0.5">|</span>
              )}

            {job.tech_tags.map((tag) => {
              // 대소문자 무시 비교로 프로필 보유 기술과 일치하는 태그 강조
              const isMatched = highlightedSkillSet.has(
                tag.trim().toLowerCase(),
              );
              return (
                <span
                  key={tag}
                  className={`jp-mono px-2 py-0.5 rounded-md text-[11px] transition-colors ${
                    isMatched
                      ? "bg-[#00A6E8]/18 text-[#63E4FF] font-bold border border-[#00D2FF]/40"
                      : "bg-[#08101E] text-[#7892B5] border border-[#172844]"
                  }`}
                >
                  #{tag}
                </span>
              );
            })}
          </div>

          {/* 카드 액션 버튼: 이벤트 버블링 차단으로 아코디언 오작동 방지 */}
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex items-center gap-2 self-end md:self-auto shrink-0"
          >
            {/* 지원 완료(APPLIED) 상태는 UpdatableJobStatus로 Undo 복원이 불가하므로 패스 버튼을 숨김 */}
            {!isApplied && (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onPassJob(job);
                }}
                className="px-3 py-1.5 rounded-xl text-xs font-semibold text-[#7F98BA] hover:text-rose-300 bg-[#070D19] hover:bg-rose-500/10 border border-[#1A2D4A] hover:border-rose-500/35 transition-colors"
              >
                패스
              </button>
            )}

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onOpenForApply(job.id);
              }}
              className={`inline-flex items-center gap-1.5 px-4 py-1.5 rounded-xl text-xs font-bold transition-all shadow-md ${
                isApplied
                  ? "bg-[#15243D] text-slate-300 hover:bg-[#1C3050] border border-[#263E66]"
                  : "bg-gradient-to-r from-[#FF6A1A] to-[#FF9E1B] hover:from-[#FF792E] hover:to-[#FFB038] text-[#080F1C] shadow-[#FF7A1A]/25"
              }`}
            >
              <span>{isApplied ? "공고 다시 열기" : "공고 열기 & 지원"}</span>
              <ExternalLink className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* 펼친 상태: 공고 상세 요약 및 이력서·포트폴리오 매핑 아코디언 */}
      {isExpanded && (
        <JobAccordion
          job={job}
          profiles={profiles}
          defaultProfile={assignedProfile}
          blacklistKeywords={blacklistKeywords}
        />
      )}
    </article>
  );
}

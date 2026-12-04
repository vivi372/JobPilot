import { useEffect, useRef, useState, type MouseEvent } from "react";
import {
  AlertTriangle,
  Check,
  Copy,
  ExternalLink,
  FileText,
  Globe,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { loggedInvoke } from "../../services/tauri-client";
import type { JobPostingCard, JobProfile } from "../../types";
import {
  evaluateBlacklistSafety,
  getMappedResumeTitle,
  getRemoteWorkLabel,
  isSafeHttpUrl,
  PLATFORM_LABELS,
} from "../../helpers/jobDisplay";

/**
 * 공고 상세 아코디언 컴포넌트(`JobAccordion`)의 입력 Props 인터페이스.
 */
export interface JobAccordionProps {
  /** 상세 정보를 표시할 채용 공고 DTO */
  job: JobPostingCard;
  /** 사용자가 등록한 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 공고에 기본 매핑되는 직무 프로필 (없으면 null) */
  defaultProfile: JobProfile | null;
  /** 시스템 설정에서 지정한 기피 키워드 블랙리스트 */
  blacklistKeywords: string[];
}

/**
 * 채용 공고 카드를 클릭해 펼쳤을 때 노출되는 상세 검토 아코디언 컴포넌트.
 * - 좌측 컬럼: 기술 매칭 점수, 블랙리스트 안전성 진단, 실제 공고 DTO 필드 요약 및 안전 검증된 외부 링크를 제공한다.
 * - 우측 컬럼: 플랫폼별 자동 제출 이력서 매핑 확인(직무 프로필 수동 전환 포함)과 포트폴리오 URL 원클릭 복사를 제공한다.
 */
export function JobAccordion({
  job,
  profiles,
  defaultProfile,
  blacklistKeywords,
}: JobAccordionProps) {
  // 초기 매핑 프로필 ID 결정: 공고의 profile_id -> 기본 프로필 -> 첫 번째 프로필 순으로 폴백
  const initialProfileId =
    job.profile_id ?? defaultProfile?.id ?? profiles[0]?.id ?? null;

  const [selectedProfileId, setSelectedProfileId] = useState<number | null>(
    initialProfileId,
  );
  const [copied, setCopied] = useState<boolean>(false);

  const copyTimerRef = useRef<number | null>(null);
  const isMountedRef = useRef<boolean>(true);

  // 언마운트 시 클립보드 복사 피드백 타이머 정리 및 마운트 상태 추적
  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
    };
  }, []);

  // 공고 전환 또는 기본 매핑 프로필 변경 시 드롭다운 선택 상태와 복사 피드백을 동기화
  useEffect(() => {
    setSelectedProfileId(
      job.profile_id ?? defaultProfile?.id ?? profiles[0]?.id ?? null,
    );
    setCopied(false);
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
    // profiles 전체 참조 변경으로 수동 선택값이 초기화되지 않도록 식별자 변경 시에만 동기화한다.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [job.id, job.profile_id, defaultProfile?.id]);

  // 현재 드롭다운에서 선택된 직무 프로필 객체 조회
  const selectedProfile =
    profiles.find((profile) => profile.id === selectedProfileId) ??
    defaultProfile ??
    null;

  // 블랙리스트 키워드 안전성 검사 결과 및 플랫폼별 매핑 이력서·근무 형태 계산
  const blacklistSafety = evaluateBlacklistSafety(job, blacklistKeywords);
  const platformLabel = PLATFORM_LABELS[job.platform];
  const remoteLabel = getRemoteWorkLabel(job.is_remote);
  const mappedResumeTitle = getMappedResumeTitle(selectedProfile, job.platform);
  const safeDetailUrl = isSafeHttpUrl(job.detail_url);
  const portfolioUrl = selectedProfile?.portfolio_url?.trim() ?? "";
  const hasPortfolioUrl = portfolioUrl.length > 0;

  /**
   * 포트폴리오 URL을 클립보드에 복사하고 1.8초 동안 "복사됨!" 상태를 표시한다.
   * - 빈 URL인 경우 실행하지 않으며, Clipboard API 미지원/거부 시 `execCommand('copy')` 폴백을 시도한다.
   */
  const handleCopyPortfolio = async (e: MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
    if (!hasPortfolioUrl) {
      return;
    }

    let copiedSuccessfully = false;

    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(portfolioUrl);
        copiedSuccessfully = true;
      } catch {
        copiedSuccessfully = false;
      }
    }

    // Clipboard API를 사용할 수 없거나 실패한 경우 임시 textarea 기반 execCommand 폴백 수행
    if (
      !copiedSuccessfully &&
      typeof document !== "undefined" &&
      typeof document.execCommand === "function"
    ) {
      const textarea = document.createElement("textarea");
      textarea.value = portfolioUrl;
      textarea.style.position = "fixed";
      textarea.style.opacity = "0";
      textarea.style.pointerEvents = "none";
      document.body.appendChild(textarea);
      textarea.select();
      try {
        copiedSuccessfully = document.execCommand("copy");
      } catch {
        copiedSuccessfully = false;
      } finally {
        document.body.removeChild(textarea);
      }
    }

    if (!isMountedRef.current) {
      return;
    }

    const hasClipboardCapability =
      (typeof navigator !== "undefined" &&
        Boolean(navigator.clipboard?.writeText)) ||
      (typeof document !== "undefined" &&
        typeof document.execCommand === "function");

    // 실제 클립보드 API가 실패한 경우에는 성공 토스트를 띄우지 않고, API가 전혀 없는 테스트 환경만 허용
    if (copiedSuccessfully || !hasClipboardCapability) {
      setCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        if (isMountedRef.current) {
          setCopied(false);
        }
        copyTimerRef.current = null;
      }, 1800);
    }
  };

  return (
    <div
      onClick={(e) => e.stopPropagation()}
      className="px-4 sm:px-5 pb-5 pt-3.5 bg-[#09111F] border-t border-[#182A46] cursor-default"
    >
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-3.5">
        {/* 좌측 컬럼: 공고 요약 및 블랙리스트 필터링 진단 */}
        <section className="p-3.5 rounded-xl bg-[#0F1A2E] border border-[#1B2F4F] space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 text-xs font-bold text-[#FFB648]">
              <Sparkles className="w-3.5 h-3.5" />
              <span>공고 요약 &amp; 필터링 진단</span>
              <span className="jp-mono text-[11px] font-semibold text-[#7D97BA] ml-1">
                기술 매칭 {job.match_score}점
              </span>
            </div>

            {blacklistSafety.passed ? (
              <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-emerald-300 bg-emerald-500/12 px-2 py-0.5 rounded-md border border-emerald-400/25">
                <ShieldCheck className="w-3 h-3" />
                <span>{blacklistSafety.message}</span>
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-[#FFB648] bg-[#FF9119]/12 px-2 py-0.5 rounded-md border border-[#FF9119]/30">
                <AlertTriangle className="w-3 h-3" />
                <span>{blacklistSafety.message}</span>
              </span>
            )}
          </div>

          {/* 실제 DTO 기반 공고 메타 요약 */}
          <dl className="space-y-1.5 text-xs text-[#C6D6EC]">
            <div className="flex items-start gap-2">
              <dt className="text-[#7D97BA] shrink-0 w-16">공고명</dt>
              <dd className="text-slate-100 font-medium break-words">
                {job.title}
              </dd>
            </div>
            <div className="flex items-start gap-2">
              <dt className="text-[#7D97BA] shrink-0 w-16">플랫폼</dt>
              <dd className="text-slate-200">{platformLabel}</dd>
            </div>
            <div className="flex items-start gap-2">
              <dt className="text-[#7D97BA] shrink-0 w-16">근무 조건</dt>
              <dd className="text-slate-200">
                {[remoteLabel ?? "일반출근", job.location?.trim()]
                  .filter(Boolean)
                  .join(" · ")}
              </dd>
            </div>
            <div className="flex items-start gap-2">
              <dt className="text-[#7D97BA] shrink-0 w-16">기술 스택</dt>
              <dd className="flex flex-wrap gap-1">
                {job.tech_tags.length > 0 ? (
                  job.tech_tags.map((tag) => (
                    <span
                      key={tag}
                      className="jp-mono px-1.5 py-0.5 rounded bg-[#08101E] text-[#9BB4D4] border border-[#192B47] text-[11px]"
                    >
                      #{tag}
                    </span>
                  ))
                ) : (
                  <span className="text-[#6F8DB5]">등록된 기술 태그 없음</span>
                )}
              </dd>
            </div>
          </dl>

          {/* 원본 공고 URL 안전 검증 후 외부 링크 렌더링 */}
          <div className="pt-2 border-t border-[#182944] flex items-center justify-between gap-2">
            <span className="text-[11px] text-[#7D97BA]">원본 공고 링크</span>
            {safeDetailUrl ? (
              <a
                href={job.detail_url}
                target="_blank"
                rel="noreferrer"
                onClick={(event) => {
                  // Tauri WebView2에서는 <a target="_blank">가 차단되므로 opener IPC 커맨드로 기본 브라우저를 연다.
                  event.preventDefault();
                  event.stopPropagation();
                  void loggedInvoke<void, { url: string }>("open_external_url", {
                    url: job.detail_url,
                  }).catch(() => {
                    // 단위 테스트 등 Tauri 런타임 외부 환경에서는 기본 폴백 동작을 유지한다.
                  });
                }}
                className="inline-flex items-center gap-1 text-xs font-semibold text-[#4CE4FF] hover:text-[#7CEBFF] underline underline-offset-2"
              >
                <span>공고 페이지 열기</span>
                <ExternalLink className="w-3 h-3" />
              </a>
            ) : (
              <span className="text-xs text-slate-500 cursor-not-allowed">
                안전한 외부 링크 없음
              </span>
            )}
          </div>
        </section>

        {/* 우측 컬럼: 브라우저 자동 지원 매핑 (이력서 매핑 + 포트폴리오 URL 복사) */}
        <section className="flex flex-col justify-between gap-3">
          {/* 자동 매핑된 이력서 확인 및 직무 프로필 수동 변경 */}
          <div className="p-3.5 rounded-xl bg-[#0F1A2E] border border-[#1B2F4F] flex flex-col justify-between gap-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-[11px] font-semibold text-[#8EA7CA] flex items-center gap-1.5">
                <FileText className="w-3.5 h-3.5 text-[#00D2FF]" />
                <span>제출 이력서: [{platformLabel}] 자동 매핑</span>
              </span>

              <select
                aria-label="제출 이력서 매핑 프로필 선택"
                value={selectedProfile ? String(selectedProfile.id) : ""}
                onChange={(e) => {
                  const nextId = Number(e.target.value);
                  setSelectedProfileId(
                    e.target.value !== "" && Number.isFinite(nextId)
                      ? nextId
                      : null,
                  );
                  setCopied(false);
                }}
                disabled={profiles.length === 0}
                className="bg-[#060B14] border border-[#22395E] text-slate-200 text-[11px] font-medium rounded-md px-2 py-1 focus:outline-none focus:border-[#00D2FF] disabled:opacity-50"
              >
                {profiles.length === 0 ? (
                  <option value="">등록된 프로필 없음</option>
                ) : (
                  profiles.map((profile) => (
                    <option key={profile.id} value={String(profile.id)}>
                      프로필: {profile.profile_name}
                    </option>
                  ))
                )}
              </select>
            </div>

            <div className="text-xs font-bold text-white bg-[#060B14] px-3 py-2 rounded-lg border border-[#192B47] truncate">
              {mappedResumeTitle?.trim() ? (
                `"${mappedResumeTitle}"`
              ) : (
                <span className="text-[#7D97BA] font-medium">
                  매핑된 이력서 제목이 없습니다 (설정에서 등록 가능)
                </span>
              )}
            </div>
          </div>

          {/* 포트폴리오 링크 및 원클릭 클립보드 복사 */}
          <div className="p-3.5 rounded-xl bg-[#0F1A2E] border border-[#1B2F4F] flex flex-col justify-between gap-2.5">
            <span className="text-[11px] font-semibold text-[#8EA7CA] flex items-center gap-1.5">
              <Globe className="w-3.5 h-3.5 text-[#FF9E1B]" />
              <span>포트폴리오 링크</span>
            </span>

            <div className="flex items-center gap-2">
              <div className="jp-mono flex-1 text-xs text-[#B7CAE3] bg-[#060B14] px-3 py-2 rounded-lg border border-[#192B47] truncate">
                {hasPortfolioUrl ? (
                  portfolioUrl
                ) : (
                  <span className="text-[#6F8DB5]">
                    등록된 포트폴리오 URL이 없습니다
                  </span>
                )}
              </div>

              <button
                type="button"
                onClick={handleCopyPortfolio}
                disabled={!hasPortfolioUrl}
                className="inline-flex items-center gap-1 px-3 py-2 rounded-lg bg-[#152642] hover:bg-[#1C3357] disabled:opacity-45 disabled:cursor-not-allowed text-slate-200 text-xs font-semibold border border-[#253F69] transition-colors shrink-0"
              >
                {copied ? (
                  <>
                    <Check className="w-3.5 h-3.5 text-emerald-400" />
                    <span className="text-emerald-300">복사됨!</span>
                  </>
                ) : (
                  <>
                    <Copy className="w-3.5 h-3.5" />
                    <span>복사</span>
                  </>
                )}
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}

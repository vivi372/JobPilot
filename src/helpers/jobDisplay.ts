/**
 * 채용 공고 카드·헤더·아코디언 UI에서 공통으로 사용하는 순수 표시 및 포맷팅 헬퍼 모듈.
 * - 도메인 DTO 타입은 반드시 `../types`에서 `import type`으로만 참조하며 로컬 재선언을 금지한다.
 */
import type {
  JobPlatform,
  JobPostingCard,
  JobProfile,
  JobSortOrder,
  PlatformType,
} from "../types";

/**
 * 상단 헤더 플랫폼 필터 토글 칩에 사용하는 전체 플랫폼 선택 옵션 목록.
 */
export const PLATFORM_FILTER_OPTIONS: readonly {
  value: PlatformType;
  label: string;
}[] = [
  { value: "ALL", label: "전체" },
  { value: "SARAMIN", label: "사람인" },
  { value: "JOBKOREA", label: "잡코리아" },
  { value: "INCRUIT", label: "인크루트" },
];

/**
 * 개별 채용 플랫폼 코드(`SARAMIN`, `JOBKOREA`, `INCRUIT`)에 대응하는 한글 표시 라벨 맵.
 */
export const PLATFORM_LABELS: Record<JobPlatform, string> = {
  SARAMIN: "사람인",
  JOBKOREA: "잡코리아",
  INCRUIT: "인크루트",
};

/**
 * 상단 정렬 드롭다운에서 제공하는 5가지 공고 정렬 기준 옵션 목록.
 */
export const SORT_OPTIONS: readonly {
  value: JobSortOrder;
  label: string;
}[] = [
  { value: "RRF_DESC", label: "RRF 앙상블 점수순 (기본)" },
  { value: "MATCH_SCORE_DESC", label: "기술 매칭 점수순" },
  { value: "CREATED_AT_DESC", label: "최신순" },
  { value: "APPLICANTS_ASC", label: "지원자 적은순" },
  { value: "DEADLINE_ASC", label: "마감 임박순" },
];

/**
 * 공고의 RRF 점수 및 기술 매칭 점수를 화면 표시용 0~100 정수로 정규화한다.
 * - `NaN`/`Infinity` 등 비정상 수치는 `0`으로 방어한다.
 * - Rust `RankingService`가 산출한 0~100 종합 점수(`match_score > 0`)를 우선 사용하고,
 *   테스트 픽스처 등에서 `match_score`가 미설정(`<= 0`)인 경우에만 `rrf_score`를 백분위 폴백으로 변환한다.
 */
export function getDisplayRrfScore(
  job: Pick<JobPostingCard, "rrf_score" | "match_score">,
): number {
  const matchScore = Number.isFinite(job.match_score) ? job.match_score : 0;
  if (matchScore > 0) {
    return Math.min(100, Math.round(matchScore));
  }

  const rrfScore = Number.isFinite(job.rrf_score) ? job.rrf_score : 0;
  if (rrfScore > 0) {
    // 1 이하의 원시 RRF 점수(예: 0.95)는 백분율(95)로 환산하고, 1 초과 값은 정수 반올림으로 상한 100 적용
    return rrfScore > 1
      ? Math.min(100, Math.round(rrfScore))
      : Math.min(100, Math.round(rrfScore * 100));
  }

  return 0;
}

/**
 * 정규화된 RRF/매칭 점수 구간에 따라 뱃지 Tailwind 색상 클래스를 반환한다.
 * - 90점 이상: 에메랄드(초록) 강조
 * - 75~89점: 블루(파랑) 강조
 * - 75점 미만: 슬레이트(회색) 기본 톤
 */
export function getRrfBadgeStyleClass(score: number): string {
  const safeScore = Number.isFinite(score) ? score : 0;
  if (safeScore >= 90) {
    return "bg-emerald-500/20 text-emerald-400 border-emerald-400/35";
  }
  if (safeScore >= 75) {
    return "bg-blue-500/20 text-blue-400 border-blue-400/35";
  }
  return "bg-slate-700/40 text-slate-400 border-slate-600/50";
}

/**
 * 채용 플랫폼별 구분 뱃지에 적용할 Tailwind 색상 클래스를 반환한다.
 */
export function getPlatformBadgeClass(platform: JobPlatform): string {
  switch (platform) {
    case "SARAMIN":
      return "bg-[#00A6E8]/12 text-[#5AD4FF] border-[#00A6E8]/30";
    case "JOBKOREA":
      return "bg-[#1D5FBF]/20 text-[#86BAFF] border-[#2C72D9]/35";
    case "INCRUIT":
      return "bg-[#FF9119]/12 text-[#FFB85C] border-[#FF9119]/30";
    default:
      return "bg-[#142238] text-slate-300 border-[#223759]";
  }
}

/**
 * 원격근무 코드(`is_remote`)를 UI 칩 표시용 한글 라벨로 변환한다.
 * - `2`: `"풀재택"`, `1`: `"하이브리드"`, 그 외(`0` 등): `null` 반환
 */
export function getRemoteWorkLabel(isRemote: number): string | null {
  if (isRemote === 2) {
    return "풀재택";
  }
  if (isRemote === 1) {
    return "하이브리드";
  }
  return null;
}

/**
 * 마감일 문자열을 파싱하여 화면 표시 텍스트와 3일 이하 마감 임박 여부(`isUrgent`)를 계산한다.
 * - `null` 또는 공백 문자열이면 `{ text: "상시채용", isUrgent: false }`를 반환한다.
 * - `D-N` 형식 또는 `YYYY-MM-DD`(ISO 날짜 포함) 형식을 감지해 잔여 일수 `<= 3`일 때 임박 상태로 판별한다.
 */
export function formatDeadlineDisplay(
  deadline: string | null,
): { text: string; isUrgent: boolean } {
  const trimmed = deadline?.trim() ?? "";
  if (!trimmed) {
    return { text: "상시채용", isUrgent: false };
  }

  // 이미 "D-1" 또는 "D-2 (12/02)" 형태로 포맷된 문자열인 경우 숫자 일수를 추출한다.
  const dDayMatch = /^D-(\d+)/i.exec(trimmed);
  if (dDayMatch) {
    const days = Number(dDayMatch[1]);
    return {
      text: trimmed,
      isUrgent: Number.isFinite(days) && days <= 3,
    };
  }

  if (/^D-DAY\b/i.test(trimmed) || trimmed.includes("오늘 마감")) {
    return { text: trimmed, isUrgent: true };
  }

  // "YYYY-MM-DD" 또는 ISO 타임스탬프 문자열인 경우 로컬 자정 기준으로 잔여 일수를 산출한다.
  const isoDateMatch = /^(\d{4})-(\d{2})-(\d{2})(?:T.*)?$/.exec(trimmed);
  if (isoDateMatch) {
    const year = Number(isoDateMatch[1]);
    const month = Number(isoDateMatch[2]);
    const day = Number(isoDateMatch[3]);
    const targetDate = new Date(year, month - 1, day);

    // 월/일 오버플로(예: 2026-02-31) 방어 검증
    if (
      targetDate.getFullYear() === year &&
      targetDate.getMonth() === month - 1 &&
      targetDate.getDate() === day
    ) {
      const now = new Date();
      const todayMidnight = new Date(
        now.getFullYear(),
        now.getMonth(),
        now.getDate(),
      );
      const diffDays = Math.round(
        (targetDate.getTime() - todayMidnight.getTime()) / 86_400_000,
      );
      const dateText = `${isoDateMatch[1]}-${isoDateMatch[2]}-${isoDateMatch[3]}`;

      if (diffDays === 0) {
        return { text: `D-Day (${dateText})`, isUrgent: true };
      }
      if (diffDays > 0) {
        return { text: `D-${diffDays} (${dateText})`, isUrgent: diffDays <= 3 };
      }
      return { text: `마감 (${dateText})`, isUrgent: false };
    }
  }

  return { text: trimmed, isUrgent: false };
}

/**
 * 직무 프로필에서 특정 채용 플랫폼에 매핑된 자동 제출 이력서 제목을 조회한다.
 */
export function getMappedResumeTitle(
  profile: JobProfile | null | undefined,
  platform: JobPlatform,
): string | null {
  if (!profile) {
    return null;
  }

  switch (platform) {
    case "SARAMIN":
      return profile.saramin_resume_title ?? null;
    case "JOBKOREA":
      return profile.jobkorea_resume_title ?? null;
    case "INCRUIT":
      return profile.incruit_resume_title ?? null;
    default:
      return null;
  }
}

/**
 * 공고 제목 및 기업명을 사용자 설정 블랙리스트 키워드 목록과 대조하여 안전 여부를 진단한다.
 * - 대소문자를 구분하지 않고 부분 일치 여부를 검사하며, 중복 키워드는 제거하여 반환한다.
 */
export function evaluateBlacklistSafety(
  job: Pick<JobPostingCard, "title" | "company_name">,
  blacklistKeywords: string[],
): { passed: boolean; matchedKeywords: string[]; message: string } {
  const haystack = `${job.title} ${job.company_name}`.toLowerCase();
  const seenLower = new Set<string>();
  const matchedKeywords: string[] = [];

  for (const rawKeyword of blacklistKeywords) {
    const trimmed = rawKeyword.trim();
    if (!trimmed) continue;

    const lower = trimmed.toLowerCase();
    if (seenLower.has(lower)) continue;

    if (haystack.includes(lower)) {
      seenLower.add(lower);
      matchedKeywords.push(trimmed);
    }
  }

  if (matchedKeywords.length === 0) {
    return {
      passed: true,
      matchedKeywords: [],
      message: "기피 키워드 미검출",
    };
  }

  return {
    passed: false,
    matchedKeywords,
    message: `기피 키워드 검출: ${matchedKeywords.join(", ")}`,
  };
}

/**
 * 외부 링크(`detail_url` 등)가 안전한 `http:` 또는 `https:` 프로토콜인지 검증한다.
 * - `javascript:`, `data:` 등 위험한 URL 스킴의 브라우저 실행을 사전에 차단하기 위해 사용한다.
 */
export function isSafeHttpUrl(rawUrl: string | null | undefined): boolean {
  const trimmed = rawUrl?.trim() ?? "";
  if (!trimmed) {
    return false;
  }

  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

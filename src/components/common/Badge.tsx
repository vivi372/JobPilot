import type { ReactNode } from "react";
import { Check, Eye, Sparkles } from "lucide-react";
import type { JobPlatform, JobStatusValue } from "../../types";
import {
  getPlatformBadgeClass,
  getRemoteWorkLabel,
  getRrfBadgeStyleClass,
  PLATFORM_LABELS,
} from "../../helpers/jobDisplay";

/**
 * 공용 배지(`Badge`) 컴포넌트에서 지원하는 시각적 스타일 변형 타입.
 */
export type BadgeVariant =
  | "default"
  | "cyan"
  | "emerald"
  | "amber"
  | "rose"
  | "slate";

/**
 * 범용 `Badge` 컴포넌트 속성 인터페이스.
 */
export interface BadgeProps {
  /** 배지 배경·테두리·텍스트 색상 변형 (기본값: `"default"`) */
  variant?: BadgeVariant;
  /** 추가 Tailwind CSS 클래스 문자열 */
  className?: string;
  /** 마우스 오버 시 표시할 툴팁 텍스트 */
  title?: string;
  /** 배지 내부에 렌더링할 콘텐츠 */
  children: ReactNode;
}

/**
 * 변형(`variant`)별 기본 Deep Aero Navy 색상 클래스 매핑 테이블.
 */
const BADGE_VARIANT_CLASSES: Record<BadgeVariant, string> = {
  default: "bg-[#152540] text-slate-200 border-[#233B61]",
  cyan: "bg-[#00D2FF]/12 text-[#5CE4FF] border-[#00D2FF]/30",
  emerald: "bg-emerald-500/15 text-emerald-300 border-emerald-400/35",
  amber:
    "bg-gradient-to-r from-[#FF6A1A]/20 to-[#FFB300]/20 text-[#FFB648] border-[#FF9E1B]/40",
  rose: "bg-rose-500/12 text-rose-300 border-rose-500/30",
  slate: "bg-slate-700/40 text-slate-400 border-slate-600/50",
};

/**
 * 공고 카드 및 상태 표시 영역에서 재사용하는 공용 칩/배지 컴포넌트.
 */
export function Badge({
  variant = "default",
  className = "",
  title,
  children,
}: BadgeProps) {
  return (
    <span
      title={title}
      className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold border ${BADGE_VARIANT_CLASSES[variant]} ${className}`.trim()}
    >
      {children}
    </span>
  );
}

/**
 * RRF 종합 랭킹 점수(`0~100`) 배지 속성 인터페이스.
 */
export interface RrfScoreBadgeProps {
  /** 화면 표시용으로 정규화된 RRF/매칭 점수 */
  score: number;
  /** 상세 매칭 점수 등을 안내하는 선택적 툴팁 문자열 */
  title?: string;
}

/**
 * 공고의 RRF 앙상블 점수를 점수 구간별 색상(90+: 에메랄드, 75~89: 블루, 75 미만: 슬레이트)으로 표시하는 배지.
 */
export function RrfScoreBadge({ score, title }: RrfScoreBadgeProps) {
  // 비정상 숫자(NaN, Infinity) 입력 시 0점으로 방어하여 UI 깨짐을 방지한다.
  const safeScore = Number.isFinite(score) ? Math.round(score) : 0;

  return (
    <span
      title={title}
      className={`jp-mono inline-flex items-center gap-1 px-2.5 py-0.5 rounded-lg text-xs font-bold border ${getRrfBadgeStyleClass(
        safeScore,
      )}`}
    >
      <Sparkles className="w-3 h-3" aria-hidden="true" />
      <span>적합도 {safeScore}%</span>
    </span>
  );
}

/**
 * 원격근무 유형 배지 속성 인터페이스.
 */
export interface RemoteWorkBadgeProps {
  /** 원격근무 코드 (`0`: 일반출근, `1`: 하이브리드, `2`: 풀재택) */
  isRemote: number;
}

/**
 * `is_remote` 코드가 재택(`2`) 또는 하이브리드(`1`)인 경우에만 근무 형태 칩을 렌더링한다.
 */
export function RemoteWorkBadge({ isRemote }: RemoteWorkBadgeProps) {
  const label = getRemoteWorkLabel(isRemote);

  // 일반 출근(`0`) 등 별도 원격근무 라벨이 없으면 칩을 생략한다.
  if (!label) {
    return null;
  }

  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium bg-[#00D2FF]/12 text-[#5CE4FF] border border-[#00D2FF]/30">
      {label}
    </span>
  );
}

/**
 * 채용 플랫폼 구분 배지 속성 인터페이스.
 */
export interface PlatformBadgeProps {
  /** 공고 출처 채용 플랫폼 식별자 (`SARAMIN` | `JOBKOREA` | `INCRUIT`) */
  platform: JobPlatform;
}

/**
 * 채용 플랫폼 코드를 한글 라벨과 브랜드 컬러 칩으로 렌더링하는 배지 컴포넌트.
 */
export function PlatformBadge({ platform }: PlatformBadgeProps) {
  const label = PLATFORM_LABELS[platform] ?? platform;

  return (
    <span
      className={`inline-flex items-center px-2 py-0.5 rounded-md text-[11px] font-semibold border ${getPlatformBadgeClass(
        platform,
      )}`}
    >
      {label}
    </span>
  );
}

/**
 * 공고 지원 진행 상태 배지 속성 인터페이스.
 */
export interface JobStatusBadgeProps {
  /** 공고의 현재 상태 (`NEW` | `VIEWED` | `APPLIED` | `PASS`) */
  status: JobStatusValue;
}

/**
 * 공고가 열람 중(`VIEWED`)이거나 지원 완료(`APPLIED`)된 경우 시각적 진행 상태 배지를 표시한다.
 * - `NEW` 또는 `PASS` 상태에서는 배지를 렌더링하지 않는다.
 */
export function JobStatusBadge({ status }: JobStatusBadgeProps) {
  if (status === "VIEWED") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold bg-[#00D2FF]/12 text-[#5CE4FF] border border-[#00D2FF]/30">
        <Eye className="w-3 h-3" aria-hidden="true" />
        <span>검토 중</span>
      </span>
    );
  }

  if (status === "APPLIED") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-bold bg-emerald-500/15 text-emerald-300 border border-emerald-400/35">
        <Check className="w-3 h-3" aria-hidden="true" />
        <span>지원 완료 ✔</span>
      </span>
    );
  }

  // 미열람(`NEW`) 및 숨김(`PASS`) 상태는 별도 상태 배지를 표시하지 않는다.
  return null;
}

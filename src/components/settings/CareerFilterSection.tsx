import { Briefcase } from "lucide-react";
import type { CareerFilter } from "../../types";

/** 최소 경력 드롭다운 선택지 (0년=신입 ~ 10년, 15년, 20년) */
const MIN_CAREER_OPTIONS: Array<{ value: number; label: string }> = [
  { value: 0, label: "0년(신입)" },
  { value: 1, label: "1년" },
  { value: 2, label: "2년" },
  { value: 3, label: "3년" },
  { value: 4, label: "4년" },
  { value: 5, label: "5년" },
  { value: 6, label: "6년" },
  { value: 7, label: "7년" },
  { value: 8, label: "8년" },
  { value: 9, label: "9년" },
  { value: 10, label: "10년" },
  { value: 15, label: "15년" },
  { value: 20, label: "20년" },
];

/** 최대 경력 드롭다운 선택지 (1년 ~ 10년, 15년, 20년, 제한 없음) */
const MAX_CAREER_OPTIONS: Array<{ value: number | null; label: string }> = [
  { value: 1, label: "1년" },
  { value: 2, label: "2년" },
  { value: 3, label: "3년" },
  { value: 4, label: "4년" },
  { value: 5, label: "5년" },
  { value: 6, label: "6년" },
  { value: 7, label: "7년" },
  { value: 8, label: "8년" },
  { value: 9, label: "9년" },
  { value: 10, label: "10년" },
  { value: 15, label: "15년" },
  { value: 20, label: "20년" },
  { value: null, label: "제한 없음" },
];

export interface CareerFilterSectionProps {
  /** 현재 경력 조건 필터 값 */
  value: CareerFilter;
  /** 경력 조건 변경 시 호출되는 콜백 */
  onChange: (next: CareerFilter) => void;
  /** 비활성화 여부 */
  disabled?: boolean;
}

/**
 * 최소~최대 경력 드롭다운 및 [신입 포함] / [경력무관 포함] 체크박스를 제공하는 설정 섹션.
 */
export function CareerFilterSection({
  value,
  onChange,
  disabled = false,
}: CareerFilterSectionProps) {
  const handleMinChange = (rawValue: string) => {
    const nextMin = Number(rawValue);
    // 최대 연차가 최소 연차보다 작아지지 않도록 자동 보정
    const nextMax =
      value.career_max !== null && value.career_max < nextMin
        ? Math.max(nextMin, 1)
        : value.career_max;

    onChange({
      ...value,
      career_min: nextMin,
      career_max: nextMax,
    });
  };

  const handleMaxChange = (rawValue: string) => {
    const nextMax = rawValue === "" ? null : Number(rawValue);
    onChange({
      ...value,
      career_max: nextMax,
    });
  };

  return (
    <div className="space-y-2.5 pt-2 border-t border-[#1A2D4B]">
      <span className="flex items-center gap-1.5 text-[11px] font-semibold text-[#8EA7CA]">
        <Briefcase className="w-3.5 h-3.5 text-[#00D2FF]" aria-hidden="true" />
        <span>경력 조건 필터</span>
      </span>

      <div className="flex items-center gap-2">
        <label htmlFor="jp-career-min" className="sr-only">
          최소 경력
        </label>
        <select
          id="jp-career-min"
          aria-label="최소 경력"
          disabled={disabled}
          value={String(value.career_min)}
          onChange={(e) => handleMinChange(e.target.value)}
          className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF] disabled:opacity-50"
        >
          {MIN_CAREER_OPTIONS.map((opt) => (
            <option key={opt.value} value={String(opt.value)}>
              {opt.label}
            </option>
          ))}
        </select>

        <span className="text-xs font-semibold text-[#7D97BA]">~</span>

        <label htmlFor="jp-career-max" className="sr-only">
          최대 경력
        </label>
        <select
          id="jp-career-max"
          aria-label="최대 경력"
          disabled={disabled}
          value={value.career_max === null ? "" : String(value.career_max)}
          onChange={(e) => handleMaxChange(e.target.value)}
          className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF] disabled:opacity-50"
        >
          {MAX_CAREER_OPTIONS.map((opt) => (
            <option
              key={opt.value === null ? "unlimited" : opt.value}
              value={opt.value === null ? "" : String(opt.value)}
              disabled={opt.value !== null && opt.value < value.career_min}
            >
              {opt.label}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-wrap items-center gap-4 pt-0.5">
        <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-300 cursor-pointer select-none">
          <input
            type="checkbox"
            disabled={disabled}
            checked={value.include_newbie}
            onChange={(e) =>
              onChange({ ...value, include_newbie: e.target.checked })
            }
            className="w-3.5 h-3.5 rounded border-[#243B61] bg-[#060B14] text-[#00D2FF] focus:ring-[#00D2FF]"
          />
          <span>신입 포함</span>
        </label>

        <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-300 cursor-pointer select-none">
          <input
            type="checkbox"
            disabled={disabled}
            checked={value.include_irrelevant}
            onChange={(e) =>
              onChange({ ...value, include_irrelevant: e.target.checked })
            }
            className="w-3.5 h-3.5 rounded border-[#243B61] bg-[#060B14] text-[#00D2FF] focus:ring-[#00D2FF]"
          />
          <span>경력무관 포함</span>
        </label>
      </div>
    </div>
  );
}

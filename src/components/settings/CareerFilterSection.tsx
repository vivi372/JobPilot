import { useEffect, useRef, useState } from "react";
import { Briefcase, Check, ChevronDown } from "lucide-react";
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
 * 최소~최대 경력 커스텀 다크 드롭다운 및 [신입 포함] / [경력무관 포함] 체크박스를 제공하는 설정 섹션.
 */
export function CareerFilterSection({
  value,
  onChange,
  disabled = false,
}: CareerFilterSectionProps) {
  const [openMenu, setOpenMenu] = useState<"min" | "max" | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!openMenu) return;

    const handleOutsideClick = (event: MouseEvent) => {
      if (
        containerRef.current &&
        !containerRef.current.contains(event.target as Node)
      ) {
        setOpenMenu(null);
      }
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpenMenu(null);
      }
    };

    document.addEventListener("mousedown", handleOutsideClick);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handleOutsideClick);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [openMenu]);

  const handleMinSelect = (nextMin: number) => {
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
    setOpenMenu(null);
  };

  const handleMaxSelect = (nextMax: number | null) => {
    if (nextMax !== null && nextMax < value.career_min) {
      return;
    }
    onChange({
      ...value,
      career_max: nextMax,
    });
    setOpenMenu(null);
  };

  const activeMinLabel =
    MIN_CAREER_OPTIONS.find((opt) => opt.value === value.career_min)?.label ??
    `${value.career_min}년`;
  const activeMaxLabel =
    MAX_CAREER_OPTIONS.find((opt) => opt.value === value.career_max)?.label ??
    (value.career_max === null ? "제한 없음" : `${value.career_max}년`);

  return (
    <div ref={containerRef} className="space-y-2.5 pt-2 border-t border-[#1A2D4B]">
      <span className="flex items-center gap-1.5 text-[11px] font-semibold text-[#8EA7CA]">
        <Briefcase className="w-3.5 h-3.5 text-[#00D2FF]" aria-hidden="true" />
        <span>경력 조건 필터</span>
      </span>

      <div className="flex items-center gap-2">
        {/* 최소 경력 커스텀 다크 드롭다운 */}
        <div className="relative flex-1">
          <button
            type="button"
            aria-label="최소 경력"
            aria-haspopup="listbox"
            aria-expanded={openMenu === "min"}
            disabled={disabled}
            onClick={() =>
              setOpenMenu((prev) => (prev === "min" ? null : "min"))
            }
            className={`w-full flex items-center justify-between gap-2 bg-[#060B14] border text-slate-200 text-xs font-medium rounded-lg pl-3 pr-2.5 py-1.5 transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${
              openMenu === "min"
                ? "border-[#00D2FF] text-[#7CEBFF] shadow-[0_0_0_1px_rgba(0,210,255,0.25)]"
                : "border-[#1B2E4C] hover:border-[#2A4570]"
            }`}
          >
            <span className="truncate">{activeMinLabel}</span>
            <ChevronDown
              className={`w-3.5 h-3.5 text-[#7D97BA] shrink-0 transition-transform duration-150 ${
                openMenu === "min" ? "rotate-180 text-[#4CE4FF]" : ""
              }`}
              aria-hidden="true"
            />
          </button>

          {openMenu === "min" && (
            <ul
              role="listbox"
              aria-label="최소 경력 옵션 목록"
              className="absolute left-0 right-0 mt-1.5 py-1 rounded-xl bg-[#0B1424] border border-[#1E3356] shadow-2xl shadow-black/80 z-50 backdrop-blur-md max-h-56 overflow-y-auto"
            >
              {MIN_CAREER_OPTIONS.map((opt) => {
                const isSelected = opt.value === value.career_min;
                return (
                  <li
                    key={opt.value}
                    role="option"
                    aria-selected={isSelected}
                    onClick={() => handleMinSelect(opt.value)}
                    className={`px-3 py-2 text-xs flex items-center justify-between gap-2 cursor-pointer transition-colors ${
                      isSelected
                        ? "bg-[#00D2FF]/12 text-[#5CE4FF] font-semibold"
                        : "text-slate-300 hover:bg-[#13223B] hover:text-white"
                    }`}
                  >
                    <span>{opt.label}</span>
                    {isSelected && (
                      <Check
                        className="w-3.5 h-3.5 text-[#00D2FF] shrink-0"
                        aria-hidden="true"
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>

        <span className="text-xs font-semibold text-[#7D97BA]">~</span>

        {/* 최대 경력 커스텀 다크 드롭다운 */}
        <div className="relative flex-1">
          <button
            type="button"
            aria-label="최대 경력"
            aria-haspopup="listbox"
            aria-expanded={openMenu === "max"}
            disabled={disabled}
            onClick={() =>
              setOpenMenu((prev) => (prev === "max" ? null : "max"))
            }
            className={`w-full flex items-center justify-between gap-2 bg-[#060B14] border text-slate-200 text-xs font-medium rounded-lg pl-3 pr-2.5 py-1.5 transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${
              openMenu === "max"
                ? "border-[#00D2FF] text-[#7CEBFF] shadow-[0_0_0_1px_rgba(0,210,255,0.25)]"
                : "border-[#1B2E4C] hover:border-[#2A4570]"
            }`}
          >
            <span className="truncate">{activeMaxLabel}</span>
            <ChevronDown
              className={`w-3.5 h-3.5 text-[#7D97BA] shrink-0 transition-transform duration-150 ${
                openMenu === "max" ? "rotate-180 text-[#4CE4FF]" : ""
              }`}
              aria-hidden="true"
            />
          </button>

          {openMenu === "max" && (
            <ul
              role="listbox"
              aria-label="최대 경력 옵션 목록"
              className="absolute left-0 right-0 mt-1.5 py-1 rounded-xl bg-[#0B1424] border border-[#1E3356] shadow-2xl shadow-black/80 z-50 backdrop-blur-md max-h-56 overflow-y-auto"
            >
              {MAX_CAREER_OPTIONS.map((opt) => {
                const isSelected = opt.value === value.career_max;
                const isOptionDisabled =
                  opt.value !== null && opt.value < value.career_min;
                return (
                  <li
                    key={opt.value === null ? "unlimited" : opt.value}
                    role="option"
                    aria-selected={isSelected}
                    aria-disabled={isOptionDisabled}
                    onClick={() => {
                      if (!isOptionDisabled) {
                        handleMaxSelect(opt.value);
                      }
                    }}
                    className={`px-3 py-2 text-xs flex items-center justify-between gap-2 transition-colors ${
                      isOptionDisabled
                        ? "text-slate-500/50 cursor-not-allowed"
                        : isSelected
                          ? "bg-[#00D2FF]/12 text-[#5CE4FF] font-semibold cursor-pointer"
                          : "text-slate-300 hover:bg-[#13223B] hover:text-white cursor-pointer"
                    }`}
                  >
                    <span>{opt.label}</span>
                    {isSelected && (
                      <Check
                        className="w-3.5 h-3.5 text-[#00D2FF] shrink-0"
                        aria-hidden="true"
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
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

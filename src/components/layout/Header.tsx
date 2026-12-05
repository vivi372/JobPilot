import { useEffect, useRef, useState } from "react";
import { Check, CheckCircle2, ChevronDown, Settings } from "lucide-react";
import logoImg from "../../assets/logo.png";
import {
  PLATFORM_FILTER_OPTIONS,
  SORT_OPTIONS,
} from "../../helpers/jobDisplay";
import type { JobProfile, JobSortOrder, PlatformType } from "../../types";

/**
 * 상단 글로벌 네비게이션 및 제어 헤더(`Header`) 컴포넌트 속성 인터페이스.
 * - 상태 조회·변경을 위한 Zustand 훅을 직접 호출하지 않고 최상위 `App.tsx`로부터 props로만 주입받는다.
 */
export interface HeaderProps {
  /** 등록된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 현재 선택된 활성 직무 프로필 ID (미등록 시 null) */
  activeProfileId: number | null;
  /** 프로필별 공고 수 캐시 맵 (미조회 프로필은 `undefined`로 전달) */
  profileJobCounts: Record<number, number | undefined>;
  /** 현재 선택된 채용 플랫폼 필터 */
  selectedPlatform: PlatformType;
  /** 현재 선택된 공고 정렬 기준 */
  selectedSort: JobSortOrder;
  /** 지원 완료(`APPLIED`) 공고 숨김 토글 상태 */
  hideApplied: boolean;
  /** 지원 완료(`APPLIED`) 공고만 보기 토글 상태 */
  onlyApplied?: boolean;
  /** 공고 수집/조회 진행 중 여부 */
  isCrawling?: boolean;
  /** 직무 프로필 탭 선택 핸들러 */
  onSelectProfile: (profileId: number) => void;
  /** 채용 플랫폼 필터 선택 핸들러 */
  onSelectPlatform: (platform: PlatformType) => void;
  /** 정렬 기준 변경 핸들러 */
  onChangeSort: (order: JobSortOrder) => void;
  /** 지원 완료 공고 숨김 토글 핸들러 */
  onToggleHideApplied: () => void;
  /** 지원 완료 공고만 보기 토글 핸들러 */
  onToggleOnlyApplied?: () => void;
  /** 다중 검색어 수집 및 RRF 랭킹 시작 핸들러 */
  onTriggerCrawl?: () => void;
  /** 우측 설정 드로어 열기 핸들러 */
  onOpenSettings: () => void;
}

/**
 * JobPilot 상단 스티키 제어 헤더 컴포넌트.
 * - 브랜드 로고(`logo.png`), 플랫폼 필터 칩, 직무 프로필 탭, 5종 정렬 드롭다운, 수집 트리거, 설정 버튼을 제공한다.
 */
export function Header({
  profiles,
  activeProfileId,
  profileJobCounts,
  selectedPlatform,
  selectedSort,
  hideApplied,
  onlyApplied = false,
  onSelectProfile,
  onSelectPlatform,
  onChangeSort,
  onToggleHideApplied,
  onToggleOnlyApplied,
  onOpenSettings,
}: HeaderProps) {
  const [isSortMenuOpen, setIsSortMenuOpen] = useState(false);
  const sortDropdownRef = useRef<HTMLDivElement | null>(null);

  // 커스텀 정렬 드롭다운 외부 클릭 또는 Escape 입력 시 메뉴를 닫는다.
  useEffect(() => {
    if (!isSortMenuOpen) {
      return;
    }

    const handlePointerDown = (event: MouseEvent) => {
      if (
        sortDropdownRef.current &&
        !sortDropdownRef.current.contains(event.target as Node)
      ) {
        setIsSortMenuOpen(false);
      }
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setIsSortMenuOpen(false);
      }
    };

    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [isSortMenuOpen]);

  const activeSortLabel =
    SORT_OPTIONS.find((option) => option.value === selectedSort)?.label ??
    "추천순";

  return (
    <header className="sticky top-0 z-30 bg-[#0B1424]/95 backdrop-blur-md border-b border-[#182944] shadow-xl shadow-black/35">
      <div className="max-w-[1440px] w-full mx-auto px-5 sm:px-8 lg:px-10">
        {/* 상단 1행: JobPilot 브랜드 로고 / 플랫폼 필터 칩 / 설정 버튼 */}
        <div className="h-16 flex items-center justify-between gap-3 border-b border-[#16253E]">
          <div className="flex items-center gap-3 min-w-0">
            <img
              src={logoImg}
              alt="JobPilot 로고"
              className="h-7 sm:h-9 w-auto shrink-0 object-contain drop-shadow-[0_2px_8px_rgba(0,210,255,0.2)]"
            />
            <div className="flex flex-col justify-center min-w-0">
              <div className="flex items-center gap-1.5">
                <h1 className="jp-brand text-lg font-extrabold tracking-tight text-white leading-none">
                  Job
                  <span className="bg-gradient-to-r from-[#00D2FF] via-[#48D6FF] to-[#FF9E1B] bg-clip-text text-transparent">
                    Pilot
                  </span>
                </h1>
                <span className="jp-mono text-[10px] font-semibold px-1.5 py-0.5 rounded bg-[#00D2FF]/12 text-[#4CE4FF] border border-[#00D2FF]/25 leading-none">
                  RRF
                </span>
              </div>
              <p className="text-[11px] text-[#7A94B8] mt-1 leading-none hidden sm:block truncate">
                Multi-Query 앙상블 구직 오토파일럿
              </p>
            </div>
          </div>

          {/* 채용 플랫폼 필터 토글 칩 (전체 / 사람인 / 잡코리아 / 인크루트) */}
          <div
            role="group"
            aria-label="채용 플랫폼 필터"
            className="flex items-center bg-[#060B14] p-1 rounded-xl border border-[#192B47] overflow-x-auto"
          >
            {PLATFORM_FILTER_OPTIONS.map((option) => {
              const active = selectedPlatform === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onSelectPlatform(option.value)}
                  className={`px-3 py-1.5 rounded-lg text-xs font-semibold transition-all whitespace-nowrap ${
                    active
                      ? "bg-[#12243F] text-[#4CE4FF] shadow-sm border border-[#00D2FF]/35"
                      : "text-[#7F98BA] hover:text-slate-200 border border-transparent"
                  }`}
                >
                  {option.label}
                </button>
              );
            })}
          </div>

          {/* 우측 설정 드로어 열기 버튼 */}
          <button
            type="button"
            onClick={onOpenSettings}
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-[#112038] hover:bg-[#172B4A] text-slate-200 border border-[#22395E] text-xs font-semibold transition-colors shrink-0"
            title="프로필, 다중 검색어 및 Gemini API 설정"
          >
            <Settings className="w-3.5 h-3.5 text-[#00D2FF]" aria-hidden="true" />
            <span>설정</span>
          </button>
        </div>

        {/* 상단 2행: 직무 프로필 탭 + 지원완료 제외 토글 + 5종 정렬 드롭다운 + 수집 트리거 */}
        <div className="py-2.5 flex flex-wrap items-center justify-between gap-3">
          {/* 직무 프로필 탭 네비게이션 */}
          <nav
            aria-label="직무 프로필 탭"
            className="flex items-center gap-1.5 overflow-x-auto"
          >
            {profiles.length === 0 ? (
              <span className="text-xs text-[#7A94B8] px-2 py-1">
                등록된 직무 프로필 없음
              </span>
            ) : (
              profiles.map((profile) => {
                const active = activeProfileId === profile.id;
                const count = profileJobCounts[profile.id];

                return (
                  <button
                    key={profile.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => onSelectProfile(profile.id)}
                    className={`px-3 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 transition-all whitespace-nowrap ${
                      active
                        ? "bg-[#00D2FF]/15 text-[#5CE4FF] border border-[#00D2FF]/45"
                        : "text-[#849EC2] hover:bg-[#111F36] hover:text-slate-200 border border-transparent"
                    }`}
                  >
                    <span>{profile.profile_name}</span>
                    {/* 아직 조회되지 않은 탭(undefined)은 0으로 오인되지 않도록 카운트 배지를 생략한다 */}
                    {typeof count === "number" && (
                      <span
                        className={`jp-mono px-1.5 py-0.5 rounded-full text-[11px] leading-none ${
                          active
                            ? "bg-[#00D2FF]/25 text-[#A3F1FF]"
                            : "bg-[#122036] text-[#7D97BA]"
                        }`}
                      >
                        {count}
                      </span>
                    )}
                  </button>
                );
              })
            )}
          </nav>

          {/* 우측 정렬 및 수집 제어 영역 */}
          <div className="flex items-center gap-2 ml-auto">
            <button
              type="button"
              aria-pressed={hideApplied}
              onClick={onToggleHideApplied}
              className={`px-2.5 py-1.5 rounded-lg text-xs font-medium border transition-colors flex items-center gap-1.5 ${
                hideApplied
                  ? "bg-emerald-500/12 border-emerald-400/35 text-emerald-300"
                  : "bg-[#060B14] border-[#1A2D4A] text-[#7F98BA] hover:text-slate-200"
              }`}
            >
              <CheckCircle2 className="w-3.5 h-3.5" aria-hidden="true" />
              <span>지원완료 제외</span>
            </button>

            {onToggleOnlyApplied && (
              <button
                type="button"
                aria-pressed={onlyApplied}
                onClick={onToggleOnlyApplied}
                className={`px-2.5 py-1.5 rounded-lg text-xs font-medium border transition-colors flex items-center gap-1.5 ${
                  onlyApplied
                    ? "bg-[#00D2FF]/15 border-[#00D2FF]/45 text-[#5CE4FF]"
                    : "bg-[#060B14] border-[#1A2D4A] text-[#7F98BA] hover:text-slate-200"
                }`}
              >
                <CheckCircle2 className="w-3.5 h-3.5" aria-hidden="true" />
                <span>지원한 공고만</span>
              </button>
            )}

            {/* 5종 공고 정렬 기준 커스텀 다크 드롭다운 */}
            <div ref={sortDropdownRef} className="relative">
              <button
                type="button"
                aria-label="공고 정렬 기준"
                aria-haspopup="listbox"
                aria-expanded={isSortMenuOpen}
                onClick={() => setIsSortMenuOpen((prev) => !prev)}
                className={`flex items-center justify-between gap-2 min-w-[152px] bg-[#060B14] border text-slate-200 text-xs font-medium rounded-lg pl-3 pr-2.5 py-1.5 transition-colors cursor-pointer ${
                  isSortMenuOpen
                    ? "border-[#00D2FF] text-[#7CEBFF] shadow-[0_0_0_1px_rgba(0,210,255,0.25)]"
                    : "border-[#1A2D4A] hover:border-[#2A4570]"
                }`}
              >
                <span className="truncate">정렬: {activeSortLabel}</span>
                <ChevronDown
                  className={`w-3.5 h-3.5 text-[#7D97BA] shrink-0 transition-transform duration-150 ${
                    isSortMenuOpen ? "rotate-180 text-[#4CE4FF]" : ""
                  }`}
                  aria-hidden="true"
                />
              </button>

              {isSortMenuOpen && (
                <ul
                  role="listbox"
                  aria-label="공고 정렬 옵션 목록"
                  className="absolute right-0 mt-1.5 w-48 py-1 rounded-xl bg-[#0B1424] border border-[#1E3356] shadow-2xl shadow-black/80 z-50 backdrop-blur-md"
                >
                  {SORT_OPTIONS.map((option) => {
                    const isSelected = option.value === selectedSort;
                    return (
                      <li
                        key={option.value}
                        role="option"
                        aria-selected={isSelected}
                        data-value={option.value}
                        onClick={() => {
                          onChangeSort(option.value);
                          setIsSortMenuOpen(false);
                        }}
                        className={`px-3 py-2 text-xs flex items-center justify-between gap-2 cursor-pointer transition-colors ${
                          isSelected
                            ? "bg-[#00D2FF]/12 text-[#5CE4FF] font-semibold"
                            : "text-slate-300 hover:bg-[#13223B] hover:text-white"
                        }`}
                      >
                        <span>{option.label}</span>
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
        </div>
      </div>
    </header>
  );
}

import { useState } from "react";
import { Cpu, KeyRound, X } from "lucide-react";
import logoImg from "../../assets/logo.png";
import type {
  AppSettings,
  JobProfile,
  LinkedSocialProvider,
  SaveProfileInput,
} from "../../types";
import { ProfileSettingsTab } from "./ProfileSettingsTab";
import { SystemSettingsTab } from "./SystemSettingsTab";

/**
 * 우측 설정 슬라이드 드로어(`SettingsDrawer`) 컴포넌트의 Props 인터페이스.
 */
export interface SettingsDrawerProps {
  /** 드로어 열림 여부 */
  isOpen: boolean;
  /** 드로어 닫기 콜백 (백드롭 클릭 및 닫기 버튼 공용) */
  onClose: () => void;
  /** 저장된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 현재 상단 직무 탭에서 활성화된 프로필 ID */
  activeProfileId: number | null;
  /** 스토어에 캐시된 최근 AI 추천 검색어 목록 */
  recommendedKeywords: string[];
  /** AI 검색어 추천 요청 진행 중 여부 */
  isGeneratingKeywords: boolean;
  /** 직무 프로필 저장 진행 중 여부 */
  isSavingProfile: boolean;
  /** 직무 프로필 생성/수정 저장 콜백 */
  onSaveProfile: (input: SaveProfileInput) => Promise<JobProfile>;
  /** 직무 프로필 삭제 콜백 */
  onDeleteProfile?: (profileId: number) => Promise<void>;
  /** 직무명과 기술 스택 기반 AI 검색어 추천 콜백 */
  onGenerateKeywords: (
    profileName: string,
    techTags: string[],
  ) => Promise<string[]>;
  /** 현재 앱 전역 설정 객체 (초기 로드 전 null) */
  settings: AppSettings | null;
  /** LLM이 추천한 기피 키워드 후보 목록 */
  recommendedBlacklist?: string[];
  /** AI 기피 키워드 추천 진행 중 여부 */
  isRecommendingBlacklist?: boolean;
  /** 전역 설정 저장 진행 중 여부 */
  isSavingSettings: boolean;
  /** 전역 설정 저장 콜백 */
  onSaveSettings: (newSettings: AppSettings) => Promise<void>;
  /** AI 기피 키워드 추천 요청 콜백 */
  onRecommendBlacklist?: (profileNames: string[]) => Promise<string[]>;
  /** 인앱 오버레이 소셜 인증 모달 열기 콜백 */
  onOpenSocialAuth?: (provider: Exclude<LinkedSocialProvider, "NONE">) => void;
}

/**
 * 우측 슬라이드-오버 환경 설정 드로어 컴포넌트.
 *
 * - `isOpen === false`일 때는 DOM에 아무것도 렌더링하지 않는다(`null` 반환).
 * - 상단 브랜드 로고(`logo.png`)와 함께 `'profiles'`(직무 프로필 관리) 및 `'system'`(시스템 설정) 2개 탭을 전환 제공한다.
 */
export function SettingsDrawer({
  isOpen,
  onClose,
  profiles,
  activeProfileId,
  recommendedKeywords,
  isGeneratingKeywords,
  isSavingProfile,
  onSaveProfile,
  onDeleteProfile,
  onGenerateKeywords,
  settings,
  recommendedBlacklist = [],
  isRecommendingBlacklist = false,
  isSavingSettings,
  onSaveSettings,
  onRecommendBlacklist,
  onOpenSocialAuth,
}: SettingsDrawerProps) {
  const [activeTab, setActiveTab] = useState<"profiles" | "system">("profiles");

  if (!isOpen) {
    return null;
  }

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/65 backdrop-blur-xs">
      {/* 좌측 반투명 백드롭 클릭 시 드로어 닫기 */}
      <div className="flex-1" onClick={onClose} aria-hidden="true" />

      <aside
        role="dialog"
        aria-modal="true"
        aria-label="JobPilot 환경 설정"
        className="w-full max-w-xl bg-[#0B1424] border-l border-[#1C2F4E] h-full flex flex-col shadow-2xl"
      >
        {/* 드로어 상단 헤더 */}
        <div className="px-6 py-4 border-b border-[#182944] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <img
              src={logoImg}
              alt="JobPilot Logo"
              className="h-7 w-auto object-contain shrink-0"
            />
            <h2 className="jp-brand text-base font-extrabold text-white">
              JobPilot 환경 설정
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="설정 닫기"
            title="설정 닫기"
            className="p-1.5 rounded-lg text-[#7D97BA] hover:text-white hover:bg-[#14233C] transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* 드로어 내부 2탭 네비게이션 */}
        <div
          role="tablist"
          aria-label="설정 카테고리"
          className="px-6 pt-3 border-b border-[#182944] flex gap-5 text-xs font-semibold overflow-x-auto"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "profiles"}
            onClick={() => setActiveTab("profiles")}
            className={`pb-3 flex items-center gap-1.5 border-b-2 whitespace-nowrap transition-colors ${
              activeTab === "profiles"
                ? "border-[#00D2FF] text-[#4CE4FF]"
                : "border-transparent text-[#7D97BA] hover:text-slate-200"
            }`}
          >
            <Cpu className="w-3.5 h-3.5" />
            <span>직무 프로필 관리</span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "system"}
            onClick={() => setActiveTab("system")}
            className={`pb-3 flex items-center gap-1.5 border-b-2 whitespace-nowrap transition-colors ${
              activeTab === "system"
                ? "border-[#00D2FF] text-[#4CE4FF]"
                : "border-transparent text-[#7D97BA] hover:text-slate-200"
            }`}
          >
            <KeyRound className="w-3.5 h-3.5" />
            <span>시스템 설정</span>
          </button>
        </div>

        {/* 드로어 스크롤 본문 */}
        <div className="flex-1 overflow-y-auto p-6">
          {activeTab === "profiles" ? (
            <ProfileSettingsTab
              profiles={profiles}
              activeProfileId={activeProfileId}
              recommendedKeywords={recommendedKeywords}
              isGeneratingKeywords={isGeneratingKeywords}
              recommendedBlacklist={recommendedBlacklist}
              isRecommendingBlacklist={isRecommendingBlacklist}
              isSavingProfile={isSavingProfile}
              settings={settings}
              onSaveProfile={onSaveProfile}
              onDeleteProfile={onDeleteProfile}
              onGenerateKeywords={onGenerateKeywords}
              onRecommendBlacklist={onRecommendBlacklist}
              onSaveSettings={onSaveSettings}
            />
          ) : (
            <SystemSettingsTab
              settings={settings}
              profileNames={profiles.map((p) => p.profile_name)}
              recommendedBlacklist={recommendedBlacklist}
              isRecommendingBlacklist={isRecommendingBlacklist}
              isSavingSettings={isSavingSettings}
              onSaveSettings={onSaveSettings}
              onRecommendBlacklist={onRecommendBlacklist}
              onOpenSocialAuth={onOpenSocialAuth}
            />
          )}
        </div>

        {/* 드로어 하단 푸터 */}
        <div className="px-6 py-4 border-t border-[#182944] bg-[#08101E] flex items-center justify-between">
          <span className="text-[11px] text-[#7D97BA]">
            모든 프로필 및 설정은 로컬 SQLite DB와 동기화됩니다.
          </span>
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl bg-gradient-to-r from-[#0095D9] to-[#00B8F0] hover:from-[#00A6ED] hover:to-[#18CCFF] text-[#04101E] text-xs font-bold transition-colors"
          >
            완료
          </button>
        </div>
      </aside>
    </div>
  );
}

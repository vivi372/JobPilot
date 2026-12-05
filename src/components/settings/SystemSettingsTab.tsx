import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Link2,
  Loader2,
  MapPin,
  Plus,
  RefreshCw,
  ShieldCheck,
  Unlink,
  Wand2,
  X,
} from "lucide-react";
import { useTauriEvent } from "../../hooks/useTauriEvent";
import { extractErrorMessage, loggedInvoke } from "../../services/tauri-client";
import { useSettingsStore } from "../../store";
import type {
  AppSettings,
  LinkedSocialProvider,
  OpenSocialAuthWebviewParams,
  SessionLinkedPayload,
} from "../../types";

/**
 * 시스템 및 필터 설정 탭(`SystemSettingsTab`) 컴포넌트의 Props 인터페이스.
 */
export interface SystemSettingsTabProps {
  /** 백엔드에서 조회한 현재 앱 전역 설정 객체 (초기 로드 전 null) */
  settings: AppSettings | null;
  /** 등록된 직무 프로필 이름 목록 (AI 기피어 추천 프롬프트용) */
  profileNames?: string[];
  /** LLM이 추천한 기피 키워드 후보 목록 */
  recommendedBlacklist?: string[];
  /** AI 기피 키워드 추천 요청 진행 중 여부 */
  isRecommendingBlacklist?: boolean;
  /** 전역 설정 저장 IPC 진행 중 여부 */
  isSavingSettings: boolean;
  /** 수정된 전역 설정을 백엔드에 저장하는 비동기 콜백 */
  onSaveSettings: (newSettings: AppSettings) => Promise<void>;
  /** 직무명 목록 기반 AI 기피 키워드 추천 요청 콜백 */
  onRecommendBlacklist?: (profileNames: string[]) => Promise<string[]>;
  /** 인앱 오버레이 소셜 인증 모달 열기 콜백 */
  onOpenSocialAuth?: (provider: Exclude<LinkedSocialProvider, "NONE">) => void;
}

/**
 * 카카오 공식 브랜드 심볼 SVG 아이콘.
 */
function KakaoBrandIcon() {
  return (
    <svg
      viewBox="0 0 24 24"
      className="w-4 h-4 shrink-0"
      aria-hidden="true"
    >
      <path
        fill="#191919"
        d="M12 3C6.477 3 2 6.463 2 10.736c0 2.756 1.842 5.172 4.614 6.535l-1.177 4.324a.35.35 0 0 0 .537.38l5.022-3.337c.33.033.665.05 1.004.05 5.523 0 10-3.463 10-7.952C22 6.463 17.523 3 12 3z"
      />
    </svg>
  );
}

/**
 * 네이버 공식 브랜드 심볼 SVG 아이콘.
 */
function NaverBrandIcon() {
  return (
    <svg
      viewBox="0 0 24 24"
      className="w-3.5 h-3.5 shrink-0"
      aria-hidden="true"
    >
      <path
        fill="#FFFFFF"
        d="M16.273 12.845L7.376 0H0v24h7.727V11.155L16.624 24H24V0h-7.727z"
      />
    </svg>
  );
}

/**
 * 입력된 Gemini API Key가 공백 없이 유효한 형식(Google AI `AIza...` 형식 또는 15자 이상 비공백 키)인지 검사한다.
 */
function isValidGeminiKeyFormat(rawKey: string): boolean {
  const trimmed = rawKey.trim();
  if (!trimmed || /\s/.test(trimmed)) {
    return false;
  }

  return /^AIza[0-9A-Za-z_-]{10,}$/.test(trimmed) || trimmed.length >= 15;
}

/**
 * Gemini API Key 보안 마스킹 입력, 형식 검증, 기피 키워드 블랙리스트 및 선호 근무 지역을 관리하는 시스템 설정 탭 컴포넌트.
 *
 * - 보안 마스킹: API Key 입력창은 기본적으로 `type="password"`로 마스킹되며 눈 아이콘 토글 시에만 일시적으로 노출된다.
 * - 타이머 정리: `[연결 테스트]` 검증 타이머는 언마운트 시 `useEffect` cleanup으로 해제하여 테스트 환경 누수를 방지한다.
 */
export function SystemSettingsTab({
  settings,
  profileNames = [],
  recommendedBlacklist = [],
  isRecommendingBlacklist = false,
  isSavingSettings,
  onSaveSettings,
  onRecommendBlacklist,
  onOpenSocialAuth,
}: SystemSettingsTabProps) {
  const [geminiApiKey, setGeminiApiKey] = useState(
    () => settings?.gemini_api_key ?? "",
  );
  const [blacklistKeywords, setBlacklistKeywords] = useState<string[]>(
    () => settings?.blacklist_keywords ?? [],
  );
  const [preferredLocations, setPreferredLocations] = useState<string[]>(
    () => settings?.preferred_locations ?? [],
  );
  const [linkedSocialProvider, setLinkedSocialProvider] =
    useState<LinkedSocialProvider>(
      () => settings?.linked_social_provider ?? "NONE",
    );
  const [isLinkingSocial, setIsLinkingSocial] = useState(false);

  const [newBlacklistWord, setNewBlacklistWord] = useState("");
  const [newLocationWord, setNewLocationWord] = useState("");
  const [showApiKey, setShowApiKey] = useState(false);
  const [apiTestStatus, setApiTestStatus] = useState<
    "idle" | "testing" | "success" | "error"
  >("idle");
  const [saveFeedback, setSaveFeedback] = useState<{
    type: "success" | "error";
    message: string;
  } | null>(null);

  const testTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const isMountedRef = useRef(true);

  // 컴포넌트 언마운트 시 대기 중인 연결 테스트 타이머를 반드시 정리한다.
  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      if (testTimerRef.current !== null) {
        clearTimeout(testTimerRef.current);
        testTimerRef.current = null;
      }
    };
  }, []);

  // `settings`가 초기 `null`에서 로드되거나 저장 후 갱신되면 폼 초안을 동기화한다.
  useEffect(() => {
    if (!settings) {
      return;
    }
    setGeminiApiKey(settings.gemini_api_key ?? "");
    setBlacklistKeywords([...settings.blacklist_keywords]);
    setPreferredLocations([...settings.preferred_locations]);
    setLinkedSocialProvider(settings.linked_social_provider ?? "NONE");
  }, [settings]);

  // 인앱 소셜 인증 팝업(`social-auth-webview`)에서 로그인 완료 시 방출되는 네이티브 이벤트를 구독해 즉시 UI를 갱신한다.
  useTauriEvent<SessionLinkedPayload>("app://session-linked", (payload) => {
    const provider = payload?.provider;
    if (provider !== "KAKAO" && provider !== "NAVER") {
      return;
    }

    setLinkedSocialProvider(provider);
    setIsLinkingSocial(false);
    useSettingsStore.setState((state) => ({
      settings: state.settings
        ? { ...state.settings, linked_social_provider: provider }
        : state.settings,
    }));
    setSaveFeedback({
      type: "success",
      message: `${provider === "KAKAO" ? "카카오" : "네이버"} 계정 세션이 성공적으로 연동되었습니다.`,
    });
  });

  /**
   * 카카오 또는 네이버 사전 세션 연동용 인앱 오버레이 모달 웹뷰를 연다.
   */
  const handleOpenSocialAuth = async (
    provider: Exclude<LinkedSocialProvider, "NONE">,
  ) => {
    setSaveFeedback(null);
    if (onOpenSocialAuth) {
      onOpenSocialAuth(provider);
      return;
    }

    setIsLinkingSocial(true);
    try {
      await loggedInvoke<void, OpenSocialAuthWebviewParams>(
        "open_social_auth_webview",
        {
          provider,
          bounds: { x: 200, y: 100, width: 500, height: 650 },
        },
      );
    } catch (err: unknown) {
      setIsLinkingSocial(false);
      setSaveFeedback({
        type: "error",
        message: extractErrorMessage(
          err,
          "소셜 로그인 인증 창 열기에 실패했습니다.",
        ),
      });
    }
  };

  /**
   * 연동된 소셜 계정 세션을 해제(`"NONE"`)한다.
   */
  const handleUnlinkSocial = async () => {
    setIsLinkingSocial(true);
    setSaveFeedback(null);
    try {
      await loggedInvoke<void>("unlink_social_session");
      setLinkedSocialProvider("NONE");
      useSettingsStore.setState((state) => ({
        settings: state.settings
          ? { ...state.settings, linked_social_provider: "NONE" }
          : state.settings,
      }));
      setSaveFeedback({
        type: "success",
        message: "연동된 소셜 계정 세션을 해제했습니다.",
      });
    } catch (err: unknown) {
      setSaveFeedback({
        type: "error",
        message: extractErrorMessage(err, "소셜 계정 연동 해제에 실패했습니다."),
      });
    } finally {
      setIsLinkingSocial(false);
    }
  };

  /**
   * 대기 중인 API Key 형식 검증 타이머가 있다면 취소한다.
   */
  const clearPendingTestTimer = () => {
    if (testTimerRef.current !== null) {
      clearTimeout(testTimerRef.current);
      testTimerRef.current = null;
    }
  };

  /**
   * `[연결 테스트]` 버튼 클릭 시 API Key 비공백·형식 유효성을 검증한다.
   * - 라이브 Gemini 모델 호출이 아닌 로컬 형식 검증임을 사용자에게 정직하게 안내한다.
   */
  const handleTestApiKey = () => {
    clearPendingTestTimer();

    if (!geminiApiKey.trim()) {
      setApiTestStatus("error");
      return;
    }

    setApiTestStatus("testing");
    testTimerRef.current = setTimeout(() => {
      testTimerRef.current = null;
      if (!isMountedRef.current) {
        return;
      }
      setApiTestStatus(isValidGeminiKeyFormat(geminiApiKey) ? "success" : "error");
    }, 150);
  };

  /**
   * 기피 키워드 블랙리스트 칩을 중복 없이 추가한다.
   */
  const handleAddBlacklistKeyword = () => {
    const trimmed = newBlacklistWord.trim();
    if (!trimmed) {
      return;
    }

    setBlacklistKeywords((prev) =>
      prev.includes(trimmed) ? prev : [...prev, trimmed],
    );
    setNewBlacklistWord("");
  };

  /**
   * AI 추천 기피 키워드 칩 클릭 시 중복 없이 블랙리스트 목록에 추가한다.
   */
  const handleAddRecommendedBlacklist = (keyword: string) => {
    const trimmed = keyword.trim();
    if (!trimmed) {
      return;
    }
    setBlacklistKeywords((prev) =>
      prev.includes(trimmed) ? prev : [...prev, trimmed],
    );
  };

  /**
   * `[AI 기피어 추천]` 버튼 클릭 시 등록된 직무 프로필 이름을 기반으로 LLM 추천을 요청한다.
   */
  const handleRecommendBlacklist = async () => {
    if (!onRecommendBlacklist || isRecommendingBlacklist || isSavingSettings) {
      return;
    }
    setSaveFeedback(null);
    try {
      await onRecommendBlacklist(profileNames);
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setSaveFeedback({
        type: "error",
        message: extractErrorMessage(
          err,
          "AI 기피 키워드 추천 요청에 실패했습니다.",
        ),
      });
    }
  };

  const unmergedRecommendedBlacklist = recommendedBlacklist.filter(
    (kw) => kw.trim() && !blacklistKeywords.includes(kw.trim()),
  );

  /**
   * 기피 키워드 블랙리스트 칩을 삭제한다.
   */
  const handleRemoveBlacklistKeyword = (targetKeyword: string) => {
    setBlacklistKeywords((prev) =>
      prev.filter((keyword) => keyword !== targetKeyword),
    );
  };

  /**
   * 선호 근무 지역 칩을 중복 없이 추가한다.
   */
  const handleAddPreferredLocation = () => {
    const trimmed = newLocationWord.trim();
    if (!trimmed) {
      return;
    }

    setPreferredLocations((prev) =>
      prev.includes(trimmed) ? prev : [...prev, trimmed],
    );
    setNewLocationWord("");
  };

  /**
   * 선호 근무 지역 칩을 삭제한다.
   */
  const handleRemovePreferredLocation = (targetLocation: string) => {
    setPreferredLocations((prev) =>
      prev.filter((location) => location !== targetLocation),
    );
  };

  /**
   * 현재 편집 중인 API Key, 블랙리스트 키워드, 선호 근무 지역을 SQLite 백엔드에 저장한다.
   */
  const handleSave = async () => {
    if (isSavingSettings) {
      return;
    }

    setSaveFeedback(null);
    const trimmedKey = geminiApiKey.trim();

    const payload: AppSettings = {
      id: settings?.id ?? 1,
      gemini_api_key: trimmedKey || null,
      blacklist_keywords: blacklistKeywords,
      preferred_locations: preferredLocations,
      linked_social_provider: linkedSocialProvider,
    };

    try {
      await onSaveSettings(payload);
      if (!isMountedRef.current) {
        return;
      }
      setSaveFeedback({
        type: "success",
        message: "시스템 설정이 SQLite app_settings에 저장되었습니다.",
      });
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setSaveFeedback({
        type: "error",
        message: extractErrorMessage(err, "시스템 설정 저장에 실패했습니다."),
      });
    }
  };

  return (
    <div className="space-y-5">
      {/* 1. Gemini API Key 보안 마스킹 설정 카드 */}
      <div className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-4">
        <div>
          <h3 className="text-xs font-bold text-white flex items-center gap-1.5">
            <KeyRound className="w-3.5 h-3.5 text-[#00D2FF]" />
            <span>Google Gemini API Key 설정</span>
          </h3>
          <p className="text-[11px] text-[#7D97BA] mt-1 leading-relaxed">
            AI 검색어 추천 및 크롤링 공고 2차 LLM 매칭 분석에 사용됩니다.
          </p>
        </div>

        <div className="space-y-1.5">
          <label
            htmlFor="jp-gemini-api-key"
            className="block text-[11px] font-semibold text-[#8EA7CA]"
          >
            API Key (SQLite{" "}
            <code className="jp-mono text-slate-200">
              app_settings.gemini_api_key
            </code>
            )
          </label>
          <div className="relative flex items-center">
            <input
              id="jp-gemini-api-key"
              type={showApiKey ? "text" : "password"}
              value={geminiApiKey}
              onChange={(e) => {
                clearPendingTestTimer();
                setGeminiApiKey(e.target.value);
                setApiTestStatus("idle");
                if (saveFeedback) {
                  setSaveFeedback(null);
                }
              }}
              placeholder="AIzaSy..."
              autoComplete="off"
              className="jp-mono w-full bg-[#060B14] border border-[#1B2E4C] focus:border-[#00D2FF] rounded-lg pl-3 pr-10 py-2 text-xs text-slate-200 focus:outline-none"
            />
            <button
              type="button"
              onClick={() => setShowApiKey((prev) => !prev)}
              aria-label={showApiKey ? "API 키 숨기기" : "API 키 보기"}
              title={showApiKey ? "API 키 숨기기" : "API 키 보기"}
              className="absolute right-2.5 text-[#7D97BA] hover:text-slate-200 p-1"
            >
              {showApiKey ? (
                <EyeOff className="w-4 h-4" />
              ) : (
                <Eye className="w-4 h-4" />
              )}
            </button>
          </div>
        </div>

        {apiTestStatus === "success" && (
          <div
            role="status"
            className="flex items-center gap-2 px-3 py-2 rounded-lg bg-emerald-500/15 border border-emerald-400/35 text-emerald-300 text-xs"
          >
            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
            <span>
              API Key 형식 검증 완료 (저장 후 크롤링/AI 추천에 적용됩니다)
            </span>
          </div>
        )}

        {apiTestStatus === "error" && (
          <div
            role="status"
            className="flex items-center gap-2 px-3 py-2 rounded-lg bg-rose-500/15 border border-rose-500/35 text-rose-300 text-xs"
          >
            <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
            <span>
              유효하지 않은 API Key 형식입니다. 공백 없이 15자 이상 또는 AIza... 키를 입력해 주세요.
            </span>
          </div>
        )}

        <div className="flex items-center justify-end pt-1">
          <button
            type="button"
            onClick={handleTestApiKey}
            disabled={apiTestStatus === "testing" || isSavingSettings}
            className="px-3.5 py-2 rounded-xl bg-[#162744] hover:bg-[#1E345A] text-slate-200 border border-[#253F69] text-xs font-semibold transition-colors disabled:opacity-50"
          >
            {apiTestStatus === "testing" ? "검증 중..." : "연결 테스트"}
          </button>
        </div>
      </div>

      {/* 2. 기피 키워드 블랙리스트 관리 카드 */}
      <div className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <label
            htmlFor="jp-blacklist-input"
            className="flex items-center gap-1.5 text-xs font-bold text-white"
          >
            <ShieldCheck className="w-3.5 h-3.5 text-rose-400" />
            <span>기피 키워드 블랙리스트</span>
          </label>
          {onRecommendBlacklist && (
            <button
              type="button"
              onClick={() => {
                void handleRecommendBlacklist();
              }}
              disabled={isRecommendingBlacklist || isSavingSettings}
              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[#00D2FF]/15 hover:bg-[#00D2FF]/25 border border-[#00D2FF]/40 text-[#5CE4FF] text-[11px] font-semibold transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
            >
              {isRecommendingBlacklist ? (
                <Loader2 className="w-3 h-3 animate-spin" aria-hidden="true" />
              ) : (
                <Wand2 className="w-3 h-3" aria-hidden="true" />
              )}
              <span>
                {isRecommendingBlacklist ? "추천 중..." : "AI 기피어 추천"}
              </span>
            </button>
          )}
        </div>
        <p className="text-[11px] text-[#7D97BA]">
          국비, KDT, 부트캠프, 파견 등 기피 키워드가 포함된 공고를 1차 필터링하거나 카드 상세에서 경고 표시합니다.
        </p>

        <div className="flex flex-wrap gap-1.5">
          {blacklistKeywords.length === 0 ? (
            <span className="text-[11px] text-[#647D9F]">
              등록된 기피 키워드가 없습니다.
            </span>
          ) : (
            blacklistKeywords.map((keyword) => (
              <span
                key={keyword}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-md bg-rose-500/12 text-rose-300 border border-rose-500/30 text-xs font-medium"
              >
                <span>{keyword}</span>
                <button
                  type="button"
                  aria-label={`${keyword} 블랙리스트 삭제`}
                  onClick={() => handleRemoveBlacklistKeyword(keyword)}
                  className="hover:text-white"
                >
                  <X className="w-3 h-3" />
                </button>
              </span>
            ))
          )}
        </div>

        <div className="flex gap-2 pt-1">
          <input
            id="jp-blacklist-input"
            type="text"
            placeholder="기피 키워드 추가 입력 (예: 파견, SI)"
            value={newBlacklistWord}
            onChange={(e) => setNewBlacklistWord(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                handleAddBlacklistKeyword();
              }
            }}
            className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-3 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF]"
          />
          <button
            type="button"
            onClick={handleAddBlacklistKeyword}
            className="px-3 py-1.5 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-xs font-semibold text-white"
          >
            추가
          </button>
        </div>

        {/* AI 기피 키워드 추천 칩 목록 */}
        {unmergedRecommendedBlacklist.length > 0 && (
          <div className="pt-2 border-t border-[#1A2D4B] space-y-1.5">
            <span className="block text-[11px] font-semibold text-[#7D97BA]">
              AI 추천 기피어 (클릭하여 추가)
            </span>
            <div className="flex flex-wrap gap-1.5">
              {unmergedRecommendedBlacklist.map((keyword) => (
                <button
                  key={keyword}
                  type="button"
                  onClick={() => handleAddRecommendedBlacklist(keyword)}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#0A1426] hover:bg-rose-500/15 text-[#8EA7CA] hover:text-rose-200 border border-[#1F3558] hover:border-rose-400/40 text-xs font-medium transition-colors"
                >
                  <Plus className="w-3 h-3" aria-hidden="true" />
                  <span>{keyword}</span>
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      {/* 3. 선호 근무 지역 설정 카드 */}
      <div className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-2.5">
        <label
          htmlFor="jp-location-input"
          className="flex items-center gap-1.5 text-xs font-bold text-white"
        >
          <MapPin className="w-3.5 h-3.5 text-[#00D2FF]" />
          <span>선호 근무 지역</span>
        </label>
        <p className="text-[11px] text-[#7D97BA]">
          시/도 전체 또는 시/구 단위로 입력해주세요. (예: 서울 강남구, 경기 성남시 / 미입력 시 서울·경기 전체 자동 적용)
        </p>

        <div className="flex flex-wrap gap-1.5">
          {preferredLocations.length === 0 ? (
            <span className="text-[11px] text-[#647D9F]">
              등록된 선호 근무 지역이 없습니다.
            </span>
          ) : (
            preferredLocations.map((location) => (
              <span
                key={location}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#00D2FF]/12 text-[#5CE4FF] border border-[#00D2FF]/30 text-xs font-medium"
              >
                <MapPin className="w-3 h-3" />
                <span>{location}</span>
                <button
                  type="button"
                  aria-label={`${location} 선호 지역 삭제`}
                  onClick={() => handleRemovePreferredLocation(location)}
                  className="hover:text-white"
                >
                  <X className="w-3 h-3" />
                </button>
              </span>
            ))
          )}
        </div>

        <div className="flex gap-2 pt-1">
          <input
            id="jp-location-input"
            type="text"
            placeholder="예: 서울 강남구, 서울 전체, 경기 성남시"
            value={newLocationWord}
            onChange={(e) => setNewLocationWord(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                handleAddPreferredLocation();
              }
            }}
            className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-3 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF]"
          />
          <button
            type="button"
            onClick={handleAddPreferredLocation}
            className="px-3 py-1.5 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-xs font-semibold text-white"
          >
            추가
          </button>
        </div>
      </div>

      {/* 4. 세션 유지용 소셜 계정 연동 카드 */}
      <div className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-3">
        <div className="flex items-center gap-1.5 text-xs font-bold text-white">
          <Link2 className="w-3.5 h-3.5 text-[#00D2FF]" />
          <span>세션 유지용 소셜 계정 연동</span>
        </div>
        <p className="text-[11px] text-[#7D97BA] leading-relaxed">
          채용 사이트 로그인 세션 유지를 위해 사용할 소셜 계정을 1회 로그인해 두세요.
          <br />
          <span className="text-[#5CE4FF]">
            ※ 세션 유지를 위해 QR·일회용 로그인 대신 일반 ID/비밀번호 로그인(로그인 상태 유지 체크)을 이용해 주세요.
          </span>
        </p>

        {linkedSocialProvider === "NONE" ? (
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={isLinkingSocial}
              onClick={() => handleOpenSocialAuth("KAKAO")}
              className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-[#FEE500] hover:bg-[#F5DC00] text-[#191919] text-xs font-bold transition-colors disabled:opacity-50"
            >
              {isLinkingSocial ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <KakaoBrandIcon />
              )}
              <span>카카오로 세션 연동</span>
            </button>
            <button
              type="button"
              disabled={isLinkingSocial}
              onClick={() => handleOpenSocialAuth("NAVER")}
              className="inline-flex items-center gap-2 px-3.5 py-2 rounded-xl bg-[#03C75A] hover:bg-[#02B350] text-white text-xs font-bold transition-colors disabled:opacity-50"
            >
              {isLinkingSocial ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <NaverBrandIcon />
              )}
              <span>네이버로 세션 연동</span>
            </button>
          </div>
        ) : (
          <div className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-xl bg-emerald-500/10 border border-emerald-500/30">
            <div className="inline-flex items-center gap-1.5 text-xs font-semibold text-emerald-300">
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
              <span>
                {linkedSocialProvider === "KAKAO" ? "카카오" : "네이버"} 계정 세션
                설정 완료 (30일 유지)
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={isLinkingSocial}
                onClick={() => handleOpenSocialAuth(linkedSocialProvider)}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-[11px] font-semibold text-slate-200 disabled:opacity-50"
              >
                <RefreshCw className="w-3 h-3" />
                <span>재로그인</span>
              </button>
              <button
                type="button"
                disabled={isLinkingSocial}
                onClick={handleUnlinkSocial}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-[11px] font-semibold text-rose-300 disabled:opacity-50"
              >
                <Unlink className="w-3 h-3" />
                <span>연동 해제</span>
              </button>
            </div>
          </div>
        )}
      </div>

      {/* 전역 설정 저장 결과 배너 */}
      {saveFeedback && (
        <div
          role="status"
          className={`flex items-center gap-2 px-3 py-2 rounded-lg border text-xs ${
            saveFeedback.type === "success"
              ? "bg-[#00D2FF]/15 border-[#00D2FF]/35 text-[#5CE4FF]"
              : "bg-rose-500/15 border-rose-500/35 text-rose-300"
          }`}
        >
          {saveFeedback.type === "success" ? (
            <Check className="w-4 h-4 text-[#00D2FF] shrink-0" />
          ) : (
            <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
          )}
          <span>{saveFeedback.message}</span>
        </div>
      )}

      {/* [설정 저장] 액션 버튼 */}
      <div className="flex justify-end">
        <button
          type="button"
          onClick={handleSave}
          disabled={isSavingSettings}
          className="px-4 py-2 rounded-xl bg-gradient-to-r from-[#FF6A1A] to-[#FF9E1B] hover:from-[#FF792E] hover:to-[#FFB038] text-[#080F1C] text-xs font-bold shadow-md shadow-[#FF7A1A]/20 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
        >
          {isSavingSettings ? "저장 중..." : "설정 저장"}
        </button>
      </div>
    </div>
  );
}

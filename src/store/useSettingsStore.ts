import { create } from "zustand";
import { extractErrorMessage, loggedInvoke } from "../services/tauri-client";
import type {
  AppSettings,
  RecommendBlacklistParams,
  SaveSettingsParams,
  SettingsStore,
} from "../types";

/**
 * Gemini API 키, 블랙리스트 키워드, 선호 근무 지역 등 앱 전역 설정을 관리하는 Zustand 전역 스토어.
 *
 * - 목적: `app_settings` 단일 행 설정의 조회·저장과 저장 중/로딩 상태 및 오류 메시지를 중앙 관리한다.
 * - 통신 규칙: 모든 백엔드 IPC 호출은 `loggedInvoke` 인터셉터를 경유한다.
 */
export const useSettingsStore = create<SettingsStore>()((set) => ({
  settings: null,
  recommendedBlacklist: [],
  isRecommendingBlacklist: false,
  isSaving: false,
  isLoading: false,
  error: null,

  /**
   * 백엔드에서 현재 저장된 앱 전역 설정(`AppSettings`)을 조회하여 스토어 상태를 갱신한다.
   *
   * - 에러: 실패 시 `extractErrorMessage`로 정규화한 메시지를 `error`에 기록하고 `isLoading`을 해제한다.
   */
  fetchSettings: async (): Promise<void> => {
    set({ isLoading: true, error: null });

    try {
      const settings = await loggedInvoke<AppSettings>("get_settings");
      set({ settings, isLoading: false });
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "전역 설정 조회에 실패했습니다."),
        isLoading: false,
      });
    }
  },

  /**
   * 수정된 앱 전역 설정을 백엔드에 저장하고 성공 시 스토어의 `settings` 상태를 갱신한다.
   *
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 `isSaving`을 해제한 뒤 예외를 재전파한다.
   */
  saveSettings: async (newSettings: AppSettings): Promise<void> => {
    set({ isSaving: true, error: null });

    try {
      await loggedInvoke<void, SaveSettingsParams>("save_settings", {
        settings: newSettings,
      });
      set({ settings: newSettings, isSaving: false });
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "전역 설정 저장에 실패했습니다."),
        isSaving: false,
      });
      throw err;
    }
  },

  /**
   * 등록된 직무 프로필 이름 목록을 기반으로 LLM 기피 키워드(5~7개)를 추천받아 `recommendedBlacklist`에 저장한다.
   *
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 `isRecommendingBlacklist`를 해제한 뒤 예외를 재전파한다.
   */
  recommendBlacklist: async (profileNames: string[]): Promise<string[]> => {
    set({ isRecommendingBlacklist: true, error: null });

    try {
      const keywords = await loggedInvoke<string[], RecommendBlacklistParams>(
        "recommend_blacklist_keywords",
        {
          profile_names: profileNames,
        },
      );
      set({ recommendedBlacklist: keywords, isRecommendingBlacklist: false });
      return keywords;
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(
          err,
          "AI 기피 키워드 추천 요청에 실패했습니다.",
        ),
        isRecommendingBlacklist: false,
      });
      throw err;
    }
  },
}));

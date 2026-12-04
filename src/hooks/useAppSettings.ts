import { useEffect, useRef } from "react";
import { useSettingsStore } from "../store";
import type { UseAppSettingsResult } from "../types";

/**
 * Gemini API 키, 블랙리스트 키워드, 선호 지역 등 앱 전역 설정을 로드·저장하는 커스텀 훅.
 *
 * - 목적: `useSettingsStore`를 구독하고, 마운트 시 설정 객체가 아직 로드되지 않은 경우 1회 자동 조회를 수행한다.
 * - 입력:
 *   - `autoFetch`: 마운트 시 `settings === null`인 경우 전역 설정을 자동 조회할지 여부 (기본값: `true`)
 * - 반환값: 전역 설정 객체(`settings`), 저장/조회 중 여부, 오류 메시지 및 조회·저장 액션이 담긴 `UseAppSettingsResult` 객체
 * - 에러: 자동 조회(`fetchSettings`) 실패는 스토어의 `error` 상태에 기록되어 무한 재요청을 방지하며, `saveSettings` 실패 시에는 호출부로 예외를 전파한다.
 */
export function useAppSettings(autoFetch = true): UseAppSettingsResult {
  const settings = useSettingsStore((state) => state.settings);
  const recommendedBlacklist = useSettingsStore(
    (state) => state.recommendedBlacklist,
  );
  const isRecommendingBlacklist = useSettingsStore(
    (state) => state.isRecommendingBlacklist,
  );
  const isSaving = useSettingsStore((state) => state.isSaving);
  const isLoading = useSettingsStore((state) => state.isLoading);
  const error = useSettingsStore((state) => state.error);
  const fetchSettings = useSettingsStore((state) => state.fetchSettings);
  const saveSettings = useSettingsStore((state) => state.saveSettings);
  const recommendBlacklist = useSettingsStore(
    (state) => state.recommendBlacklist,
  );

  const hasRequestedRef = useRef(false);

  useEffect(() => {
    if (!autoFetch || hasRequestedRef.current) {
      return;
    }

    const state = useSettingsStore.getState();
    if (state.settings === null && !state.isLoading) {
      hasRequestedRef.current = true;
      void fetchSettings();
    }
  }, [autoFetch, fetchSettings]);

  return {
    settings,
    recommendedBlacklist,
    isRecommendingBlacklist,
    isSaving,
    isLoading,
    error,
    fetchSettings,
    saveSettings,
    recommendBlacklist,
  };
}

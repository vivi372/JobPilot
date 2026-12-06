import { useEffect, useMemo, useRef } from "react";
import { useProfileStore } from "../store";
import type { UseJobProfilesResult } from "../types";

/**
 * 직무 프로필 목록 조회·저장, 상단 직무 탭 전환 및 AI 다중 검색어 추천을 캡슐화한 커스텀 훅.
 *
 * - 목적: `useProfileStore`의 상태와 액션을 컴포넌트에 바인딩하고, 마운트 시 필요에 따라 프로필 목록을 1회 자동 조회하며 현재 선택된 `activeProfile`을 파생 계산한다.
 * - 입력:
 *   - `autoFetch`: 마운트 시 프로필 목록이 비어 있을 때 자동 조회 실행 여부 (기본값: `true`)
 * - 반환값: 프로필 목록, 활성 프로필 객체/ID, AI 추천 키워드, 로딩/에러 상태 및 제어 액션이 담긴 `UseJobProfilesResult` 객체
 * - 에러: 자동 조회(`fetchProfiles`) 실패는 스토어의 `error` 상태에 기록되어 무한 재요청을 방지하며, `saveProfile`·`generateKeywords` 실패 시에는 호출부로 예외를 전파한다.
 */
export function useJobProfiles(autoFetch = true): UseJobProfilesResult {
  const profiles = useProfileStore((state) => state.profiles);
  const activeProfileId = useProfileStore((state) => state.activeProfileId);
  const recommendedKeywords = useProfileStore(
    (state) => state.recommendedKeywords,
  );
  const isGeneratingKeywords = useProfileStore(
    (state) => state.isGeneratingKeywords,
  );
  const isLoading = useProfileStore((state) => state.isLoading);
  const error = useProfileStore((state) => state.error);
  const fetchProfiles = useProfileStore((state) => state.fetchProfiles);
  const saveProfile = useProfileStore((state) => state.saveProfile);
  const deleteProfile = useProfileStore((state) => state.deleteProfile);
  const generateKeywords = useProfileStore((state) => state.generateKeywords);
  const setActiveProfileId = useProfileStore(
    (state) => state.setActiveProfileId,
  );

  const hasRequestedRef = useRef(false);

  useEffect(() => {
    if (!autoFetch || hasRequestedRef.current) {
      return;
    }

    const state = useProfileStore.getState();
    if (state.profiles.length === 0 && !state.isLoading) {
      hasRequestedRef.current = true;
      void fetchProfiles();
    }
  }, [autoFetch, fetchProfiles]);

  const activeProfile = useMemo(
    () => profiles.find((profile) => profile.id === activeProfileId) ?? null,
    [profiles, activeProfileId],
  );

  return {
    profiles,
    activeProfile,
    activeProfileId,
    recommendedKeywords,
    isGeneratingKeywords,
    isLoading,
    error,
    fetchProfiles,
    saveProfile,
    deleteProfile,
    generateKeywords,
    setActiveProfileId,
  };
}

import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Cpu,
  FileText,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  Wand2,
  X,
} from "lucide-react";
import { extractErrorMessage } from "../../services/tauri-client";
import type {
  AppSettings,
  CareerFilter,
  JobProfile,
  SaveProfileInput,
} from "../../types";
import { DEFAULT_CAREER_FILTER } from "../../types/profile";
import { CareerFilterSection } from "./CareerFilterSection";
import { GlobalSkillSection } from "./GlobalSkillSection";

/**
 * 직무 프로필 관리 탭(`ProfileSettingsTab`) 컴포넌트의 Props 인터페이스.
 */
export interface ProfileSettingsTabProps {
  /** 저장된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 현재 상단 직무 탭에서 활성화된 프로필 ID */
  activeProfileId: number | null;
  /** 스토어에 캐시된 최근 AI 추천 검색어 목록 */
  recommendedKeywords: string[];
  /** AI 검색어 추천 요청 진행 중 여부 */
  isGeneratingKeywords: boolean;
  /** 프로필 저장 요청 진행 중 여부 */
  isSavingProfile: boolean;
  /** LLM이 추천한 기피 키워드 후보 목록 */
  recommendedBlacklist?: string[];
  /** AI 기피 키워드 추천 요청 진행 중 여부 */
  isRecommendingBlacklist?: boolean;
  /** 전역 설정 객체 (전역 역량/툴 및 맞춤 기피어 연동용, 선택 사항) */
  settings?: AppSettings | null;
  /** 직무 프로필 신규 생성 또는 수정 저장 콜백 */
  onSaveProfile: (input: SaveProfileInput) => Promise<JobProfile>;
  /** 직무 프로필 삭제 콜백 */
  onDeleteProfile?: (profileId: number) => Promise<void>;
  /** 직무명과 기술 스택 기반 AI 검색어 추천 콜백 */
  onGenerateKeywords: (
    profileName: string,
    techTags: string[],
  ) => Promise<string[]>;
  /** 직무명 기반 AI 기피 키워드 추천 요청 콜백 */
  onRecommendBlacklist?: (profileNames: string[]) => Promise<string[]>;
  /** 전역 설정 저장 콜백 (선택 사항) */
  onSaveSettings?: (newSettings: AppSettings) => Promise<void>;
}

/**
 * 선택된 `JobProfile` 또는 신규 작성 모드에 맞는 `SaveProfileInput` 초안 객체를 생성한다.
 */
function createDraftFromProfile(profile: JobProfile | null): SaveProfileInput {
  if (!profile) {
    return {
      id: null,
      profile_name: "",
      portfolio_url: "",
      tech_tags: [],
      search_keywords: [],
      blacklist_keywords: [],
      saramin_resume_title: "",
      jobkorea_resume_title: "",
      incruit_resume_title: "",
      career_filter: { ...DEFAULT_CAREER_FILTER },
      is_active: true,
    };
  }

  return {
    id: profile.id,
    profile_name: profile.profile_name,
    portfolio_url: profile.portfolio_url,
    tech_tags: [...profile.tech_tags],
    search_keywords: [...profile.search_keywords],
    blacklist_keywords: [...(profile.blacklist_keywords ?? [])],
    saramin_resume_title: profile.saramin_resume_title ?? "",
    jobkorea_resume_title: profile.jobkorea_resume_title ?? "",
    incruit_resume_title: profile.incruit_resume_title ?? "",
    career_filter: profile.career_filter
      ? { ...profile.career_filter }
      : { ...DEFAULT_CAREER_FILTER },
    is_active: profile.is_active,
  };
}

/**
 * 초기 진입 시 선택할 프로필 대상(`number | "new"`)을 결정한다.
 * - 등록된 프로필이 없으면 자동으로 `"new"`(신규 생성 모드)를 반환한다.
 */
function resolveInitialTargetId(
  profiles: JobProfile[],
  activeProfileId: number | null,
): number | "new" {
  if (profiles.length === 0) {
    return "new";
  }

  if (
    activeProfileId !== null &&
    profiles.some((profile) => profile.id === activeProfileId)
  ) {
    return activeProfileId;
  }

  return profiles[0].id;
}

/**
 * 직무 프로필 CRUD, 기술 스택 태그 관리, 다중 검색어 및 Gemini AI 검색어 추천을 담당하는 설정 탭 컴포넌트.
 *
 * - 비동기 Hydration: 초기 `profiles`가 빈 배열에서 뒤늦게 로드될 때도 현재 선택 대상과 폼 초안을 자동 동기화한다.
 * - 경합 방어: AI 추천 요청 중에는 대상 프로필 전환을 잠그고, 요청 시점의 대상 키와 응답 시점의 대상 키를 대조해 교차 오염을 차단한다.
 */
export function ProfileSettingsTab({
  profiles,
  activeProfileId,
  isGeneratingKeywords,
  isSavingProfile,
  isRecommendingBlacklist = false,
  settings = null,
  onSaveProfile,
  onDeleteProfile,
  onGenerateKeywords,
  onRecommendBlacklist,
  onSaveSettings,
}: ProfileSettingsTabProps) {
  const [selectedId, setSelectedId] = useState<number | "new">(() =>
    resolveInitialTargetId(profiles, activeProfileId),
  );

  const selectedProfile = useMemo(
    () =>
      selectedId === "new"
        ? null
        : (profiles.find((profile) => profile.id === selectedId) ?? null),
    [profiles, selectedId],
  );

  const [draft, setDraft] = useState<SaveProfileInput>(() =>
    createDraftFromProfile(selectedProfile),
  );
  const [newKeywordInput, setNewKeywordInput] = useState("");
  const [newBlacklistInput, setNewBlacklistInput] = useState("");
  const [recommendedBlacklistByTarget, setRecommendedBlacklistByTarget] =
    useState<Record<string, string[]>>({});
  const [confirmDeleteId, setConfirmDeleteId] = useState<number | null>(null);
  const [isDeletingProfile, setIsDeletingProfile] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "success" | "error";
    message: string;
  } | null>(null);

  // 사용자가 명시적으로 '+ 새 프로필 추가' 또는 '[복제]'를 눌렀는지 여부 (초기 비동기 로드 자동 선택과 구분)
  const userPickedNewRef = useRef(false);
  // 복제 클릭 시 새 프로필 생성 모드("new") 전환 직후 useEffect가 빈 초안으로 덮어쓰지 않도록 임시 보관
  const pendingDuplicateDraftRef = useRef<SaveProfileInput | null>(null);
  // 비동기 AI 추천 응답이 다른 프로필 폼에 섞이지 않도록 현재 선택 ID와 마운트 상태를 추적
  const selectedIdRef = useRef<number | "new">(selectedId);
  selectedIdRef.current = selectedId;
  const isMountedRef = useRef(true);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  // 프로필 목록이 비동기 로드되었을 때 기본 프로필 자동 선택 및 삭제/누락 대상 보정
  useEffect(() => {
    if (profiles.length === 0) {
      if (selectedId !== "new") {
        setSelectedId("new");
      }
      return;
    }

    if (selectedId === "new") {
      if (!userPickedNewRef.current) {
        setSelectedId(resolveInitialTargetId(profiles, activeProfileId));
      }
      return;
    }

    const exists = profiles.some((profile) => profile.id === selectedId);
    if (!exists) {
      setSelectedId(resolveInitialTargetId(profiles, activeProfileId));
    }
  }, [profiles, activeProfileId, selectedId]);

  // 선택 대상 프로필이 바뀌거나 백엔드 데이터가 갱신되면 폼 초안을 동기화한다.
  useEffect(() => {
    if (selectedId === "new") {
      if (pendingDuplicateDraftRef.current !== null) {
        setDraft(pendingDuplicateDraftRef.current);
        pendingDuplicateDraftRef.current = null;
        return;
      }
      setDraft(createDraftFromProfile(null));
      return;
    }

    if (selectedProfile) {
      setDraft(createDraftFromProfile(selectedProfile));
    }
  }, [selectedId, selectedProfile]);

  /**
   * 기존 직무 프로필의 내용을 새 프로필 작성 폼(`id: null`)으로 복제해 채운다.
   * - 즉시 백엔드에 저장하지 않고 사용자가 직무명·키워드를 수정한 뒤 저장하도록 유도한다.
   */
  const handleDuplicateProfile = (sourceProfile: JobProfile) => {
    if (isGeneratingKeywords || isSavingProfile) {
      return;
    }

    const duplicatedDraft: SaveProfileInput = {
      id: null,
      profile_name: `${sourceProfile.profile_name} (복사본)`,
      portfolio_url: sourceProfile.portfolio_url,
      tech_tags: [...sourceProfile.tech_tags],
      search_keywords: [...sourceProfile.search_keywords],
      blacklist_keywords: [...(sourceProfile.blacklist_keywords ?? [])],
      saramin_resume_title: sourceProfile.saramin_resume_title ?? "",
      jobkorea_resume_title: sourceProfile.jobkorea_resume_title ?? "",
      incruit_resume_title: sourceProfile.incruit_resume_title ?? "",
      is_active: true,
    };

    userPickedNewRef.current = true;
    pendingDuplicateDraftRef.current = duplicatedDraft;
    setSelectedId("new");
    setDraft(duplicatedDraft);
    setNewKeywordInput("");
    setNewBlacklistInput("");
    setConfirmDeleteId(null);
    setFeedback({
      type: "success",
      message: "프로필 내용이 복사되었습니다. 수정 후 저장해주세요.",
    });
  };

  /**
   * 편집 대상 프로필 또는 신규 생성 모드로 전환한다.
   * - AI 키워드 추천이나 저장이 진행 중일 때는 경합 방지를 위해 전환을 차단한다.
   */
  const handleSelectTarget = (targetId: number | "new") => {
    if (isGeneratingKeywords || isSavingProfile) {
      return;
    }
    userPickedNewRef.current = targetId === "new";
    setSelectedId(targetId);
    setNewKeywordInput("");
    setNewBlacklistInput("");
    setConfirmDeleteId(null);
    setFeedback(null);
  };

  // 활성화된 프로필 중 단 하나라도 requires_tech_stack이 true이면 하단 전역 역량/툴 카드를 노출한다.
  const shouldShowTechStack = useMemo(
    () =>
      profiles
        .filter((profile) => profile.is_active)
        .some((profile) => profile.requires_tech_stack === true),
    [profiles],
  );

  /**
   * 다중 검색어 칩을 중복 없이 추가한다.
   */
  const handleAddSearchKeyword = (rawValue?: string) => {
    const trimmed = (rawValue ?? newKeywordInput).trim();
    if (!trimmed) {
      return;
    }

    setDraft((prev) => {
      if (prev.search_keywords.includes(trimmed)) {
        return prev;
      }
      return { ...prev, search_keywords: [...prev.search_keywords, trimmed] };
    });

    if (rawValue === undefined) {
      setNewKeywordInput("");
    }
  };

  /**
   * 다중 검색어 칩을 제거한다.
   */
  const handleRemoveSearchKeyword = (targetKeyword: string) => {
    setDraft((prev) => ({
      ...prev,
      search_keywords: prev.search_keywords.filter(
        (keyword) => keyword !== targetKeyword,
      ),
    }));
  };

  /**
   * Gemini LLM 기반 `[AI 검색어 추천]`을 실행하고 반환 키워드를 현재 프로필의 검색어 목록에 병합한다.
   */
  const handleAiRecommend = async () => {
    if (isGeneratingKeywords || isSavingProfile) {
      return;
    }

    const trimmedName = draft.profile_name.trim();
    if (!trimmedName) {
      setFeedback({
        type: "error",
        message: "직무명을 입력한 후 AI 검색어 추천을 실행해 주세요.",
      });
      return;
    }

    setFeedback(null);
    const originTargetKey = selectedId;

    try {
      // 검색어 추천은 기술 스택에 치우치지 않도록 직무명만 LLM에 전달한다.
      const generated = await onGenerateKeywords(trimmedName, []);

      // 비동기 응답 도착 시점에 언마운트되었거나 대상 프로필이 바뀐 경우 폼 오염을 방지한다.
      if (!isMountedRef.current || selectedIdRef.current !== originTargetKey) {
        return;
      }

      // 기존 누적 병합을 제거하고 새로 추천받은 키워드 셋으로 통째로 교체(Replace)한다.
      const seen = new Set<string>();
      const replacedKeywords: string[] = [];
      for (const keyword of generated) {
        const trimmed = keyword.trim();
        if (trimmed && !seen.has(trimmed)) {
          seen.add(trimmed);
          replacedKeywords.push(trimmed);
        }
      }

      setDraft((prev) => ({
        ...prev,
        search_keywords: replacedKeywords,
      }));
      setFeedback({
        type: "success",
        message: "새로운 추천 검색어 셋으로 교체되었습니다.",
      });
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setFeedback({
        type: "error",
        message: extractErrorMessage(
          err,
          "AI 검색어 추천 요청에 실패했습니다.",
        ),
      });
    }
  };

  /**
   * 현재 편집 중인 직무 프로필 초안을 SQLite 백엔드에 저장한다.
   */
  const handleSave = async () => {
    if (isSavingProfile || isGeneratingKeywords) {
      return;
    }

    const trimmedName = draft.profile_name.trim();
    if (!trimmedName) {
      setFeedback({
        type: "error",
        message: "직무명을 입력한 후 프로필을 저장해 주세요.",
      });
      return;
    }

    const saraminTitle = draft.saramin_resume_title?.trim() ?? "";
    const jobkoreaTitle = draft.jobkorea_resume_title?.trim() ?? "";
    if (!saraminTitle && !jobkoreaTitle) {
      setFeedback({
        type: "error",
        message: "사람인 또는 잡코리아 이력서 명칭을 최소 1개 이상 입력해 주세요.",
      });
      return;
    }

    setFeedback(null);

    const payload: SaveProfileInput = {
      id: selectedId === "new" ? null : selectedId,
      profile_name: trimmedName,
      portfolio_url: "",
      tech_tags: draft.tech_tags,
      search_keywords: draft.search_keywords,
      blacklist_keywords: draft.blacklist_keywords ?? [],
      saramin_resume_title: saraminTitle || null,
      jobkorea_resume_title: jobkoreaTitle || null,
      incruit_resume_title: draft.incruit_resume_title?.trim() || null,
      career_filter: draft.career_filter ?? { ...DEFAULT_CAREER_FILTER },
      is_active: selectedProfile?.is_active ?? true,
    };

    try {
      const saved = await onSaveProfile(payload);
      if (!isMountedRef.current) {
        return;
      }

      userPickedNewRef.current = false;
      setSelectedId(saved.id);
      setDraft(createDraftFromProfile(saved));
      setFeedback({
        type: "success",
        message: `'${saved.profile_name}' 직무 프로필이 저장되었습니다.`,
      });
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setFeedback({
        type: "error",
        message: extractErrorMessage(err, "직무 프로필 저장에 실패했습니다."),
      });
    }
  };

  // 현재 편집 중인 프로필(selectedId)에 대해 추천받은 AI 기피어 중 아직 미등록된 항목만 표시한다.
  const unmergedRecommendedBlacklist = useMemo(() => {
    const current = draft.blacklist_keywords ?? [];
    const targetRecommendations =
      recommendedBlacklistByTarget[String(selectedId)] ?? [];
    return targetRecommendations.filter(
      (kw) => kw.trim() && !current.includes(kw.trim()),
    );
  }, [recommendedBlacklistByTarget, selectedId, draft.blacklist_keywords]);

  const isBusy =
    isGeneratingKeywords ||
    isSavingProfile ||
    isDeletingProfile ||
    isRecommendingBlacklist;

  /**
   * `[AI 기피어 추천]` 버튼 클릭 시 현재 직무명을 기반으로 Gemini LLM 추천을 요청한다.
   */
  const handleRecommendBlacklist = async () => {
    if (!onRecommendBlacklist || isBusy) {
      return;
    }
    const trimmedName = draft.profile_name.trim();
    if (!trimmedName) {
      setFeedback({
        type: "error",
        message: "직무명을 입력한 후 AI 기피어 추천을 실행해 주세요.",
      });
      return;
    }

    setFeedback(null);
    const originTargetKey = String(selectedId);
    try {
      const generated = await onRecommendBlacklist([trimmedName]);
      if (!isMountedRef.current) {
        return;
      }
      setRecommendedBlacklistByTarget((prev) => ({
        ...prev,
        [originTargetKey]: generated,
      }));
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setFeedback({
        type: "error",
        message: extractErrorMessage(
          err,
          "AI 기피 키워드 추천 요청에 실패했습니다.",
        ),
      });
    }
  };

  /**
   * 현재 선택된 직무 프로필을 삭제한다.
   */
  const handleDeleteSelectedProfile = async () => {
    if (!onDeleteProfile || !selectedProfile || isBusy) {
      return;
    }
    const targetId = selectedProfile.id;
    const targetName = selectedProfile.profile_name;
    setIsDeletingProfile(true);
    setFeedback(null);

    try {
      await onDeleteProfile(targetId);
      if (!isMountedRef.current) {
        return;
      }
      const remaining = profiles.filter((p) => p.id !== targetId);
      const nextTarget: number | "new" = remaining[0]?.id ?? "new";
      userPickedNewRef.current = remaining.length === 0;
      setConfirmDeleteId(null);
      setSelectedId(nextTarget);
      setDraft(createDraftFromProfile(remaining[0] ?? null));
      setFeedback({
        type: "success",
        message: `'${targetName}' 직무 프로필이 삭제되었습니다.`,
      });
    } catch (err: unknown) {
      if (!isMountedRef.current) {
        return;
      }
      setFeedback({
        type: "error",
        message: extractErrorMessage(err, "직무 프로필 삭제에 실패했습니다."),
      });
    } finally {
      if (isMountedRef.current) {
        setIsDeletingProfile(false);
      }
    }
  };

  return (
    <div className="space-y-5">
      {/* 상단 프로필 선택기 및 '+ 새 프로필 추가' 전환 바 */}
      <div className="flex flex-wrap items-center gap-2">
        {profiles.map((profile) => {
          const isSelected = selectedId === profile.id;
          return (
            <div key={profile.id} className="inline-flex items-center gap-1">
              <button
                type="button"
                disabled={isBusy}
                onClick={() => handleSelectTarget(profile.id)}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-semibold border transition-colors disabled:opacity-50 disabled:cursor-not-allowed ${
                  isSelected
                    ? "bg-[#00D2FF]/15 text-[#5CE4FF] border-[#00D2FF]/45"
                    : "bg-[#101C31] text-[#849EC2] border-[#1C3050] hover:text-slate-200 hover:border-[#2A4570]"
                }`}
              >
                <span>{profile.profile_name}</span>
                <span
                  className={`px-1.5 py-0.5 rounded text-[10px] font-bold ${
                    profile.requires_tech_stack
                      ? "bg-[#00D2FF]/15 text-[#5CE4FF]"
                      : "bg-slate-700/60 text-slate-300"
                  }`}
                >
                  {profile.requires_tech_stack ? "개발·기술" : "일반"}
                </span>
              </button>
              <button
                type="button"
                disabled={isBusy}
                onClick={() => handleDuplicateProfile(profile)}
                aria-label={`${profile.profile_name} 프로필 복제`}
                title={`${profile.profile_name} 프로필 복제`}
                className="p-1.5 rounded-lg bg-[#0A1324] text-[#7D97BA] border border-[#1B2E4C] hover:text-[#4CE4FF] hover:border-[#00D2FF]/45 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
              >
                <Copy className="w-3.5 h-3.5" aria-hidden="true" />
              </button>
            </div>
          );
        })}

        <button
          type="button"
          disabled={isBusy}
          onClick={() => handleSelectTarget("new")}
          className={`inline-flex items-center gap-1 px-3 py-1.5 rounded-xl text-xs font-semibold border transition-colors disabled:opacity-50 disabled:cursor-not-allowed ${
            selectedId === "new"
              ? "bg-[#FF9119]/15 text-[#FFB85C] border-[#FF9119]/45"
              : "bg-[#0A1324] text-[#8EA7CA] border-[#1B2E4C] hover:text-white hover:border-[#2A4570]"
          }`}
        >
          <Plus className="w-3.5 h-3.5" />
          <span>새 프로필 추가</span>
        </button>
      </div>

      {/* 프로필 편집 폼 카드 */}
      <div className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-4">
        <div className="flex items-center justify-between">
          <span className="text-sm font-bold text-white flex items-center gap-2">
            <Cpu className="w-4 h-4 text-[#00D2FF]" />
            <span>
              {selectedId === "new"
                ? "새 직무 프로필 생성"
                : `${selectedProfile?.profile_name ?? draft.profile_name} 프로필 편집`}
            </span>
          </span>
          {selectedId !== "new" && selectedProfile && (
            <div className="flex items-center gap-2 flex-wrap justify-end">
              <span
                className={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${
                  selectedProfile.requires_tech_stack
                    ? "bg-[#00D2FF]/12 text-[#5CE4FF] border-[#00D2FF]/35"
                    : "bg-slate-800 text-slate-300 border-slate-600/50"
                }`}
              >
                {selectedProfile.requires_tech_stack
                  ? "개발·기술 직무"
                  : "일반 직무"}
              </span>
              <button
                type="button"
                disabled={isBusy}
                onClick={() => handleDuplicateProfile(selectedProfile)}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#0A1324] text-[#8EA7CA] border border-[#1B2E4C] hover:text-[#4CE4FF] hover:border-[#00D2FF]/45 text-[11px] font-semibold transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                title="현재 프로필 내용을 새 프로필 폼으로 복제"
              >
                <Copy className="w-3 h-3" aria-hidden="true" />
                <span>복제</span>
              </button>
              {onDeleteProfile &&
                (confirmDeleteId === selectedProfile.id ? (
                  <div className="inline-flex items-center gap-1">
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => {
                        void handleDeleteSelectedProfile();
                      }}
                      className="px-2 py-1 rounded-lg bg-rose-500/20 text-rose-300 border border-rose-500/45 hover:bg-rose-500/30 text-[11px] font-bold transition-colors disabled:opacity-50"
                    >
                      {isDeletingProfile ? "삭제 중..." : "삭제 확인"}
                    </button>
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => setConfirmDeleteId(null)}
                      className="px-2 py-1 rounded-lg bg-[#0A1324] text-[#8EA7CA] border border-[#1B2E4C] hover:text-white text-[11px] font-semibold"
                    >
                      취소
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={() => setConfirmDeleteId(selectedProfile.id)}
                    aria-label="프로필 삭제"
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#0A1324] text-rose-300 border border-rose-500/30 hover:bg-rose-500/15 text-[11px] font-semibold transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                    title="현재 직무 프로필 삭제"
                  >
                    <Trash2 className="w-3 h-3" aria-hidden="true" />
                    <span>삭제</span>
                  </button>
                ))}
              <span className="jp-mono text-[11px] text-[#7D97BA]">
                ID #{selectedId}
              </span>
            </div>
          )}
        </div>

        {/* 직무명 */}
        <div>
          <label
            htmlFor="jp-profile-name"
            className="block text-[11px] font-semibold text-[#8EA7CA] mb-1"
          >
            직무명 <span className="text-rose-400">*</span>
          </label>
          <input
            id="jp-profile-name"
            type="text"
            value={draft.profile_name}
            onChange={(e) => {
              setDraft((prev) => ({ ...prev, profile_name: e.target.value }));
              if (feedback?.type === "error") {
                setFeedback(null);
              }
            }}
            placeholder="예: 백엔드, 프론트엔드, Rust 시스템 엔지니어"
            className="w-full bg-[#060B14] border border-[#1B2E4C] rounded-lg px-3 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF]"
          />
        </div>

        {/* 다중 검색어 (Multi-Query) 관리 영역 + [AI 검색어 추천] 버튼 */}
        <div className="p-3 rounded-xl bg-[#0A1324] border border-[#192B47] space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor="jp-search-keyword-input"
              className="text-[11px] font-bold text-slate-200 flex items-center gap-1.5"
            >
              <Search className="w-3.5 h-3.5 text-[#FF9E1B]" />
              <span>다중 검색어 (Multi-Query 병렬 수집 키워드)</span>
            </label>
            <button
              type="button"
              onClick={handleAiRecommend}
              disabled={isGeneratingKeywords || isSavingProfile}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#FF9119]/15 hover:bg-[#FF9119]/25 text-[#FFB85C] border border-[#FF9119]/40 text-[11px] font-bold transition-all disabled:opacity-50"
            >
              <Wand2
                className={`w-3 h-3 ${isGeneratingKeywords ? "animate-spin" : ""}`}
              />
              <span>
                {isGeneratingKeywords ? "LLM 분석 중..." : "AI 검색어 추천"}
              </span>
            </button>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {draft.search_keywords.length === 0 ? (
              <span className="text-[11px] text-[#647D9F]">
                등록된 검색어가 없습니다. 직접 추가하거나 [AI 검색어 추천]을 이용해 보세요.
              </span>
            ) : (
              draft.search_keywords.map((keyword) => (
                <span
                  key={keyword}
                  className="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full bg-[#FF9119]/12 text-[#FFC470] border border-[#FF9119]/30 text-[11px] font-medium"
                >
                  <span>{keyword}</span>
                  <button
                    type="button"
                    aria-label={`${keyword} 검색어 삭제`}
                    onClick={() => handleRemoveSearchKeyword(keyword)}
                    className="hover:text-white"
                  >
                    <X className="w-3 h-3" />
                  </button>
                </span>
              ))
            )}
          </div>

          <div className="flex gap-1.5">
            <input
              id="jp-search-keyword-input"
              type="text"
              placeholder="수집 검색어 직접 추가 (예: 서버 개발, Rust)"
              value={newKeywordInput}
              onChange={(e) => setNewKeywordInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  handleAddSearchKeyword();
                }
              }}
              className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1 text-xs text-slate-200 focus:outline-none focus:border-[#FF9E1B]"
            />
            <button
              type="button"
              onClick={() => handleAddSearchKeyword()}
              className="px-2.5 py-1 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-xs font-semibold text-slate-200"
            >
              추가
            </button>
          </div>
        </div>

        {/* 경력 조건 필터 (최소~최대 드롭다운 + 신입/경력무관 체크박스) */}
        <CareerFilterSection
          value={draft.career_filter ?? DEFAULT_CAREER_FILTER}
          disabled={isBusy}
          onChange={(nextCareerFilter: CareerFilter) =>
            setDraft((prev) => ({
              ...prev,
              career_filter: nextCareerFilter,
            }))
          }
        />

        {/* 프로필별 기피 키워드 블랙리스트 관리 영역 */}
        <div className="p-3 rounded-xl bg-[#0A1324] border border-[#192B47] space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor="jp-profile-blacklist-input"
              className="text-[11px] font-bold text-slate-200 flex items-center gap-1.5"
            >
              <ShieldCheck className="w-3.5 h-3.5 text-rose-400" />
              <span>직무별 기피 키워드 블랙리스트</span>
            </label>
            {onRecommendBlacklist && (
              <button
                type="button"
                onClick={() => {
                  void handleRecommendBlacklist();
                }}
                disabled={isBusy}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#00D2FF]/15 hover:bg-[#00D2FF]/25 text-[#5CE4FF] border border-[#00D2FF]/40 text-[11px] font-bold transition-all disabled:opacity-50"
              >
                <Wand2
                  className={`w-3 h-3 ${isRecommendingBlacklist ? "animate-spin" : ""}`}
                />
                <span>
                  {isRecommendingBlacklist ? "추천 중..." : "AI 기피어 추천"}
                </span>
              </button>
            )}
          </div>
          <p className="text-[11px] text-[#7D97BA]">
            이 직무 프로필에서 제외할 기피 키워드(예: SI, 파견, KDT)를 등록하면 크롤링 시 1차 필터링됩니다.
          </p>

          <div className="flex flex-wrap gap-1.5">
            {(draft.blacklist_keywords ?? []).length === 0 ? (
              <span className="text-[11px] text-[#647D9F]">
                등록된 기피 키워드가 없습니다.
              </span>
            ) : (
              (draft.blacklist_keywords ?? []).map((keyword) => (
                <span
                  key={keyword}
                  className="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full bg-rose-500/12 text-rose-300 border border-rose-500/30 text-[11px] font-medium"
                >
                  <span>{keyword}</span>
                  <button
                    type="button"
                    aria-label={`${keyword} 블랙리스트 삭제`}
                    onClick={() =>
                      setDraft((prev) => ({
                        ...prev,
                        blacklist_keywords: (prev.blacklist_keywords ?? []).filter(
                          (k) => k !== keyword,
                        ),
                      }))
                    }
                    className="hover:text-white"
                  >
                    <X className="w-3 h-3" />
                  </button>
                </span>
              ))
            )}
          </div>

          <div className="flex gap-1.5">
            <input
              id="jp-profile-blacklist-input"
              type="text"
              placeholder="기피 키워드 추가 입력 (예: 파견, SI)"
              value={newBlacklistInput}
              onChange={(e) => setNewBlacklistInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  const trimmed = newBlacklistInput.trim();
                  if (!trimmed) return;
                  setDraft((prev) => {
                    const current = prev.blacklist_keywords ?? [];
                    if (current.includes(trimmed)) return prev;
                    return { ...prev, blacklist_keywords: [...current, trimmed] };
                  });
                  setNewBlacklistInput("");
                }
              }}
              className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1 text-xs text-slate-200 focus:outline-none focus:border-rose-400"
            />
            <button
              type="button"
              onClick={() => {
                const trimmed = newBlacklistInput.trim();
                if (!trimmed) return;
                setDraft((prev) => {
                  const current = prev.blacklist_keywords ?? [];
                  if (current.includes(trimmed)) return prev;
                  return { ...prev, blacklist_keywords: [...current, trimmed] };
                });
                setNewBlacklistInput("");
              }}
              className="px-2.5 py-1 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-xs font-semibold text-slate-200"
            >
              추가
            </button>
          </div>

          {/* AI 추천 기피어 칩 목록 */}
          {unmergedRecommendedBlacklist.length > 0 && (
            <div className="pt-2 border-t border-[#182944] space-y-1.5">
              <span className="block text-[10px] font-semibold text-[#7D97BA]">
                AI 추천 기피어 (클릭하여 추가)
              </span>
              <div className="flex flex-wrap gap-1.5">
                {unmergedRecommendedBlacklist.map((keyword) => (
                  <button
                    key={keyword}
                    type="button"
                    onClick={() => {
                      const trimmed = keyword.trim();
                      if (!trimmed) return;
                      setDraft((prev) => {
                        const current = prev.blacklist_keywords ?? [];
                        if (current.includes(trimmed)) return prev;
                        return {
                          ...prev,
                          blacklist_keywords: [...current, trimmed],
                        };
                      });
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full bg-[#13233E] hover:bg-rose-500/15 text-[#8EA7CA] hover:text-rose-200 border border-[#1F3558] hover:border-rose-400/40 text-[11px] font-medium transition-colors"
                  >
                    <Plus className="w-2.5 h-2.5" aria-hidden="true" />
                    <span>{keyword}</span>
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* 채용 플랫폼별 매핑 이력서 제목 입력란 */}
        <div className="space-y-2 pt-2 border-t border-[#1A2D4B]">
          <span className="flex items-center gap-1.5 text-[11px] font-semibold text-[#8EA7CA]">
            <FileText className="w-3.5 h-3.5 text-[#00D2FF]" />
            <span>
              채용 사이트별 자동 선택 이력서 명칭{" "}
              <span className="text-rose-400">*</span>
            </span>
            <span className="text-[10px] text-[#7D97BA] font-normal">
              (최소 1개 필수)
            </span>
          </span>

          <div className="flex items-center gap-2">
            <label
              htmlFor="jp-resume-saramin"
              className="w-16 text-[11px] font-medium text-[#7D97BA] shrink-0"
            >
              사람인
            </label>
            <input
              id="jp-resume-saramin"
              type="text"
              value={draft.saramin_resume_title ?? ""}
              onChange={(e) =>
                setDraft((prev) => ({
                  ...prev,
                  saramin_resume_title: e.target.value,
                }))
              }
              placeholder="사람인 이력서 제목"
              className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF]"
            />
          </div>

          <div className="flex items-center gap-2">
            <label
              htmlFor="jp-resume-jobkorea"
              className="w-16 text-[11px] font-medium text-[#7D97BA] shrink-0"
            >
              잡코리아
            </label>
            <input
              id="jp-resume-jobkorea"
              type="text"
              value={draft.jobkorea_resume_title ?? ""}
              onChange={(e) =>
                setDraft((prev) => ({
                  ...prev,
                  jobkorea_resume_title: e.target.value,
                }))
              }
              placeholder="잡코리아 이력서 제목"
              className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF]"
            />
          </div>
        </div>

        {/* 저장/오류 피드백 배너 */}
        {feedback && (
          <div
            role="status"
            className={`flex items-center gap-2 px-3 py-2 rounded-lg border text-xs ${
              feedback.type === "success"
                ? "bg-emerald-500/15 border-emerald-400/35 text-emerald-300"
                : "bg-rose-500/15 border-rose-500/35 text-rose-300"
            }`}
          >
            {feedback.type === "success" ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
            ) : (
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
            )}
            <span>{feedback.message}</span>
          </div>
        )}

        {/* [프로필 저장] 액션 영역 */}
        <div className="flex justify-end pt-1">
          <button
            type="button"
            onClick={handleSave}
            disabled={isSavingProfile || isGeneratingKeywords}
            className="px-4 py-2 rounded-xl bg-gradient-to-r from-[#FF6A1A] to-[#FF9E1B] hover:from-[#FF792E] hover:to-[#FFB038] text-[#080F1C] text-xs font-bold shadow-md shadow-[#FF7A1A]/20 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
          >
            {isSavingProfile ? "저장 중..." : "프로필 저장"}
          </button>
        </div>
      </div>

      {/* 활성 프로필 중 기술/툴 직무가 하나 이상 있을 때만 전역 역량/툴 카드 노출 */}
      {shouldShowTechStack && settings && onSaveSettings && (
        <GlobalSkillSection
          skills={settings.global_skills ?? []}
          onSaveSkills={(nextSkills) =>
            onSaveSettings({
              ...settings,
              global_skills: nextSkills,
            })
          }
        />
      )}
    </div>
  );
}

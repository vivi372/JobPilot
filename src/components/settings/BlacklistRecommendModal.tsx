import { Check, Plus, ShieldAlert, X } from "lucide-react";
import type { QueryExpansionResponse } from "../../types";

export interface BlacklistRecommendModalProps {
  /** 직무 저장 시 반환된 AI 직무 분석 및 기피어 추천 결과 */
  expansion: QueryExpansionResponse;
  /** 현재 전역 설정에 등록된 기피어 목록 */
  currentBlacklists: string[];
  /** 기피어 칩 클릭 시 전역 블랙리스트를 토글 저장하는 콜백 */
  onToggleBlacklistKeyword: (keyword: string) => void;
  /** 추천 카드 닫기 콜백 */
  onDismiss: () => void;
}

/**
 * 직무 저장 후 Gemini(또는 폴백)가 제안한 직무 맞춤 기피어를 1클릭 칩으로 선택/해제하는 UI 카드.
 */
export function BlacklistRecommendModal({
  expansion,
  currentBlacklists,
  onToggleBlacklistKeyword,
  onDismiss,
}: BlacklistRecommendModalProps) {
  if (expansion.recommended_blacklists.length === 0) {
    return null;
  }

  const activeSet = new Set(currentBlacklists.map((k) => k.toLowerCase()));

  return (
    <div
      data-testid="blacklist-recommend-card"
      className="p-4 rounded-2xl bg-[#11192E] border border-amber-400/30 space-y-2.5"
    >
      <div className="flex items-start justify-between gap-2">
        <div className="space-y-0.5">
          <span className="text-xs font-bold text-amber-200 flex items-center gap-1.5">
            <ShieldAlert className="w-3.5 h-3.5 text-amber-400" aria-hidden="true" />
            <span>&apos;{expansion.job_title}&apos; 맞춤 기피어 추천</span>
          </span>
          {expansion.reason && (
            <p className="text-[11px] text-[#8EA7CA]">{expansion.reason}</p>
          )}
        </div>
        <button
          type="button"
          aria-label="기피어 추천 닫기"
          onClick={onDismiss}
          className="p-1 rounded-lg text-[#7D97BA] hover:text-white hover:bg-[#192844]"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="flex flex-wrap gap-1.5">
        {expansion.recommended_blacklists.map((keyword) => {
          const isAdded = activeSet.has(keyword.toLowerCase());
          return (
            <button
              key={keyword}
              type="button"
              aria-pressed={isAdded}
              onClick={() => onToggleBlacklistKeyword(keyword)}
              className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11px] font-semibold border transition-colors ${
                isAdded
                  ? "bg-rose-500/15 text-rose-200 border-rose-400/45"
                  : "bg-[#08101E] text-slate-300 border-[#22385C] hover:border-amber-400/50 hover:text-amber-200"
              }`}
            >
              {isAdded ? (
                <Check className="w-3 h-3 text-rose-300" aria-hidden="true" />
              ) : (
                <Plus className="w-3 h-3 text-amber-300" aria-hidden="true" />
              )}
              <span>{keyword}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

import { useState } from "react";
import { Sparkles, X } from "lucide-react";

/**
 * 쉼표·슬래시·줄바꿈·탭으로 구분된 문자열에서 공백을 제거하고 대소문자 중복 없이 스킬 목록을 파싱한다.
 */
function parseBulkSkills(raw: string): string[] {
  const parts = raw
    .split(/[,/\n\t]+/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0);

  const seenLower = new Set<string>();
  const unique: string[] = [];
  for (const part of parts) {
    const lower = part.toLowerCase();
    if (!seenLower.has(lower)) {
      seenLower.add(lower);
      unique.push(part);
    }
  }
  return unique;
}

export interface GlobalSkillSectionProps {
  /** 전역 보유 역량 및 활용 툴 목록 */
  skills: string[];
  /** 저장 중 여부 */
  isSaving?: boolean;
  /** 전역 스킬 목록 변경 시 저장 콜백 */
  onSaveSkills: (nextSkills: string[]) => Promise<void>;
}

/**
 * 활성 프로필 중 하나 이상이 기술스택/툴을 필요로 할 때만 하단에 노출되는 전역 역량/툴 입력 카드.
 */
export function GlobalSkillSection({
  skills,
  isSaving = false,
  onSaveSkills,
}: GlobalSkillSectionProps) {
  const [inputValue, setInputValue] = useState("");

  const appendSkills = (candidates: string[]) => {
    if (candidates.length === 0) return;
    const existingLower = new Set(skills.map((s) => s.toLowerCase()));
    const nextSkills = [...skills];
    for (const candidate of candidates) {
      if (!existingLower.has(candidate.toLowerCase())) {
        existingLower.add(candidate.toLowerCase());
        nextSkills.push(candidate);
      }
    }
    if (nextSkills.length !== skills.length) {
      void onSaveSkills(nextSkills);
    }
  };

  const handleAdd = () => {
    const parsed = parseBulkSkills(inputValue);
    if (parsed.length === 0) return;
    appendSkills(parsed);
    setInputValue("");
  };

  const handleRemove = (target: string) => {
    void onSaveSkills(skills.filter((s) => s !== target));
  };

  return (
    <div
      data-testid="global-skill-section"
      className="p-4 rounded-2xl bg-[#101C31] border border-[#1C3050] space-y-3"
    >
      <div className="flex items-center justify-between">
        <span className="text-xs font-bold text-white flex items-center gap-1.5">
          <Sparkles className="w-3.5 h-3.5 text-[#00D2FF]" aria-hidden="true" />
          <span>보유 전문 역량 및 활용 툴</span>
        </span>
        <span className="text-[10px] text-[#7D97BA]">
          모든 기술/툴 직무 프로필에 공통 적용
        </span>
      </div>

      <div className="flex flex-wrap gap-1.5">
        {skills.length === 0 ? (
          <span className="text-[11px] text-[#7D97BA]">
            등록된 보유 역량/툴이 없습니다. 아래에서 추가해 보세요.
          </span>
        ) : (
          skills.map((skill) => (
            <span
              key={skill}
              className="jp-mono inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-[#00D2FF]/15 text-[#5CE4FF] border border-[#00D2FF]/35 text-[11px] font-semibold"
            >
              <span>{skill}</span>
              <button
                type="button"
                disabled={isSaving}
                aria-label={`${skill} 전역 역량 삭제`}
                onClick={() => handleRemove(skill)}
                className="hover:text-white disabled:opacity-50"
              >
                <X className="w-3 h-3" />
              </button>
            </span>
          ))
        )}
      </div>

      <div className="flex gap-1.5">
        <input
          id="jp-global-skill-input"
          type="text"
          disabled={isSaving}
          placeholder="예: React, TypeScript, Figma, SQL (쉼표 구분 일괄 붙여넣기 가능)"
          value={inputValue}
          onChange={(e) => setInputValue(e.target.value)}
          onPaste={(e) => {
            const pasted = e.clipboardData.getData("text");
            if (/[,/\n\t]/.test(pasted)) {
              e.preventDefault();
              appendSkills(parseBulkSkills(pasted));
              setInputValue("");
            }
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              handleAdd();
            }
          }}
          className="flex-1 bg-[#060B14] border border-[#1B2E4C] rounded-lg px-2.5 py-1.5 text-xs text-slate-200 focus:outline-none focus:border-[#00D2FF] disabled:opacity-50"
        />
        <button
          type="button"
          disabled={isSaving}
          onClick={handleAdd}
          className="px-3 py-1.5 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-xs font-semibold text-slate-200 disabled:opacity-50"
        >
          추가
        </button>
      </div>
    </div>
  );
}

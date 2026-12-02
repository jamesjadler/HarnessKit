import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { TrackedSkillUpdate } from "../tracked-skill-update";
import { useEnvironmentStore } from "@/stores/environment-store";
import type { EnvironmentOverview, ManagedSkill } from "@/lib/environments";
vi.mock("@/components/shared/text-comparison", () => ({ TextComparison: () => <div>Comparison</div> }));
it("previews a tracked source and requires explicit acceptance before applying", async () => {
  const command = vi.fn().mockResolvedValue(undefined);
  const skill = {id:"skill",name:"example",members:[{id:"copy",environment:"env",provider:"codex",path:"/skills/example",fingerprint:"old",error:null}],revisions:[]} as unknown as ManagedSkill;
  useEnvironmentStore.setState({busy:false,command,data:{registry:{skills:[skill],environments:[],skill_identity_sources:{skill:"https://github.com/owner/repo/tree/main/example"},skill_update_previews:{skill:{source:"https://github.com/owner/repo/tree/main/example",snapshot:{fingerprint:"new",files:{"SKILL.md":[65]}},expected:{copy:"old"}}}},statuses:[]} as unknown as EnvironmentOverview});
  render(<TrackedSkillUpdate skill={skill} onClose={vi.fn()} />);
  await waitFor(() => expect(command).toHaveBeenCalledWith(expect.objectContaining({action:"preview_skill_update"})));
  expect(command).not.toHaveBeenCalledWith(expect.objectContaining({action:"apply_skill_update"}));
  fireEvent.click(screen.getByRole("button",{name:"Yes, keep update"}));
  await waitFor(() => expect(command).toHaveBeenCalledWith({action:"apply_skill_update",skill:"skill",member:"copy",fingerprint:"new"}));
});

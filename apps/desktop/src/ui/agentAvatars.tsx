import {
  IconBolt,
  IconCode,
  IconCompass,
  IconCpu,
  IconGitBranch,
  IconLayersLinked,
  IconShield,
  IconTerminal2,
} from "@tabler/icons-react";

export const AGENT_AVATAR_OPTIONS = [
  { id: "robot", label: "Core", color: "gray" },
  { id: "fox", label: "Terminal", color: "gray" },
  { id: "owl", label: "Code", color: "gray" },
  { id: "cat", label: "Compass", color: "gray" },
  { id: "astronaut", label: "Layers", color: "gray" },
  { id: "alien", label: "Branch", color: "gray" },
  { id: "plant", label: "Shield", color: "gray" },
  { id: "lightning", label: "Bolt", color: "gray" },
] as const;

export function AgentAvatarGlyph({ id, size = 16 }: { id?: string | null; size?: number }) {
  const props = { size, stroke: 1.5 };
  switch (id) {
    case "fox":
      return <IconTerminal2 {...props} />;
    case "owl":
      return <IconCode {...props} />;
    case "cat":
      return <IconCompass {...props} />;
    case "astronaut":
      return <IconLayersLinked {...props} />;
    case "alien":
      return <IconGitBranch {...props} />;
    case "plant":
      return <IconShield {...props} />;
    case "lightning":
      return <IconBolt {...props} />;
    case "robot":
    default:
      return <IconCpu {...props} />;
  }
}

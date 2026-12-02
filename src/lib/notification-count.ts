import type { EnvironmentOverview } from "@/lib/environments";

export function notificationPathIssues(data: EnvironmentOverview | null) {
  return data?.registry.environments.flatMap((environment) =>
      environment.providers
        .filter(
          (provider) =>
            provider.last_error &&
            !provider.disabled &&
            !data?.registry.catalog?.some(
              (c) =>
                c.environment === environment.id &&
                c.provider === provider.id &&
                (c.tracked === false || !c.enabled || c.home_enabled === false),
            ),
        )
        .map((provider) => ({ environment, provider })),
    ) ?? [];
}

export function notificationCount(data: EnvironmentOverview | null): number {
  if (!data) return 0;
  const jobs = data.registry.jobs?.filter((job) => job.status === "pending" || !!job.error).length ?? 0;
  const skills = data.registry.skills.filter((skill) => data.statuses.some((item) => item.id === skill.id && item.decision.status !== "synced" && item.decision.status !== "off")).length;
  return notificationPathIssues(data).length + jobs + skills;
}

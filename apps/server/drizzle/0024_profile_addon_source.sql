ALTER TABLE "profile" ADD COLUMN "addon_source_profile_id" uuid;--> statement-breakpoint
ALTER TABLE "profile" ADD CONSTRAINT "profile_addon_source_profile_id_profile_id_fk" FOREIGN KEY ("addon_source_profile_id") REFERENCES "public"."profile"("id") ON DELETE set null ON UPDATE no action;--> statement-breakpoint
-- The primary profile is the household's oldest. Its own flag never had an effect, so it gets no link.
UPDATE "profile" SET "addon_source_profile_id" = "primary_profile"."id"
FROM (
	SELECT DISTINCT ON ("household_id") "household_id", "id"
	FROM "profile"
	ORDER BY "household_id", "created_at"
) AS "primary_profile"
WHERE "profile"."uses_primary_addons"
	AND "profile"."household_id" = "primary_profile"."household_id"
	AND "profile"."id" <> "primary_profile"."id";

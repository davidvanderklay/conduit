CREATE TABLE "tmdb_cache" (
	"key" text PRIMARY KEY NOT NULL,
	"value" jsonb NOT NULL,
	"expires_at" timestamp with time zone NOT NULL
);
--> statement-breakpoint
CREATE INDEX "tmdb_cache_expiry_idx" ON "tmdb_cache" USING btree ("expires_at");
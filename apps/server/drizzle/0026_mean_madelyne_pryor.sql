ALTER TABLE "household" ADD COLUMN "parental_pin_hash" text;--> statement-breakpoint
ALTER TABLE "household" ADD COLUMN "parental_pin_updated_at" timestamp with time zone;--> statement-breakpoint
ALTER TABLE "profile" ADD COLUMN "pin_hash" text;--> statement-breakpoint
ALTER TABLE "profile" ADD COLUMN "pin_updated_at" timestamp with time zone;
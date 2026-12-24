import logo from "../assets/tmdb.svg"
import { Section } from "./ui/section"

/** The logo and notice TMDB's terms ask for. */
export function TmdbCredit() {
  return (
    <Section title="Movie and TV data">
      <a
        className="block space-y-3 p-5 transition hover:bg-white/[.025]"
        href="https://www.themoviedb.org"
        target="_blank"
        rel="noreferrer"
      >
        <img src={logo} alt="TMDB" className="h-3" />
        <p className="text-xs leading-5 text-zinc-400">
          This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise
          approved by TMDB.
        </p>
      </a>
    </Section>
  )
}

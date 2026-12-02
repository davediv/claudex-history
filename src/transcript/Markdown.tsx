// Untrusted text from a session, rendered as Markdown without letting it act:
// raw HTML stays text, no image is fetched from the network, and a link opens
// in the default browser only when clicked (NFR-07).

import { type MouseEvent, memo, type ReactNode, useContext } from "react";
import ReactMarkdown, {
  type Components,
  defaultUrlTransform,
  type Options,
} from "react-markdown";
import rehypeHighlight from "rehype-highlight";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";

import { useBackend } from "../bridge";
import type { FindPart } from "../bridge/generated/FindPart";
import type { Image } from "../bridge/generated/Image";
import { HitsContext } from "./find";
import { rehypeDirection } from "./rehype-direction";
import { rehypeMark } from "./rehype-mark";

/** A link that opens in the default browser, and only when clicked. */
function Link({ href, children }: { href?: string; children?: ReactNode }) {
  const backend = useBackend();
  function open(event: MouseEvent<HTMLAnchorElement>) {
    event.preventDefault();
    if (href) backend.openUrl(href).catch(() => undefined);
  }
  return (
    <a href={href} title={href} onClick={open}>
      {children}
    </a>
  );
}

/** An image in Markdown: shown when the session holds it, never fetched. */
function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  if (src?.startsWith("data:image/")) return <img src={src} alt={alt ?? ""} />;
  return <RemoteImage url={src || alt || "an image"} />;
}

/** Where an image the session only refers to lives; it is not fetched. */
function RemoteImage({ url }: { url: string }) {
  return (
    <span className="remote-image" title="Images from the web are not loaded">
      <span className="remote-image__label">Image not loaded</span>
      <span className="remote-image__url">{url}</span>
    </span>
  );
}

/** The images a message or a tool's output carries, if any. */
export function SessionImages({ images }: { images: readonly Image[] }) {
  if (images.length === 0) return null;
  return (
    <div className="message__images">
      {images.map((image, at) => (
        <SessionImage key={at} image={image} />
      ))}
    </div>
  );
}

/** An image a message carries: inline data is shown, an address is not fetched. */
function SessionImage({ image }: { image: Image }) {
  if (image.type === "remote") return <RemoteImage url={image.url} />;
  return (
    <img
      className="session-image"
      src={`data:${image.mediaType};base64,${image.data}`}
      alt="Image from the session"
    />
  );
}

const components: Components = { a: Link, img: MarkdownImage };
// An image the session holds as data is shown; every other address passes
// the default check, which keeps only safe protocols.
const urlTransform: Options["urlTransform"] = (url, key) =>
  key === "src" && url.startsWith("data:image/")
    ? url
    : defaultUrlTransform(url);
// Fenced code is highlighted by its language, never guessed; each block of
// text reads in its own direction.
const rehypePlugins: Options["rehypePlugins"] = [
  rehypeHighlight,
  rehypeDirection,
];
const AGENT: Options["remarkPlugins"] = [remarkGfm];
// What the person typed keeps its line breaks.
const PERSON: Options["remarkPlugins"] = [remarkGfm, remarkBreaks];

type MarkdownProps = {
  text: string;
  /** Keep single line breaks, as typed. */
  typed?: boolean;
  /** The part of its message the text is, for find's marks. */
  part?: FindPart;
};

/** `text` from a session, as safe Markdown with highlighted code. */
export const Markdown = memo(function Markdown({
  text,
  typed,
  part = "text",
}: MarkdownProps) {
  const { needle, active } = useContext(HitsContext);
  const plugins: Options["rehypePlugins"] = needle
    ? [
        rehypeHighlight,
        rehypeDirection,
        [
          rehypeMark,
          { needle, active: active?.part === part ? active.nth : -1 },
        ],
      ]
    : rehypePlugins;
  return (
    <div className="markdown">
      <ReactMarkdown
        remarkPlugins={typed ? PERSON : AGENT}
        rehypePlugins={plugins}
        urlTransform={urlTransform}
        components={components}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});

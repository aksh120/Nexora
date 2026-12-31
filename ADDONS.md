# Page add-ons

Choose Shields and tools → Page add-ons → Open add-on folder and save a UTF-8 JSON file there, for example `news.json`. Reopen the menu on the matching site and select the name. The current page gets one style at a time. Reloading or selecting Restore site styles removes it.

```json
{
  "version": 1,
  "name": "Quiet articles",
  "origin": "https://example.org",
  "hide": [".newsletter", "#related"],
  "reading_size": 21,
  "reduce_motion": true,
  "underline_links": true
}
```

Version, name and exact HTTP or HTTPS origin are required. Include a non-default port. Omit paths and trailing slashes. The remaining fields are optional. Use 12 to 40 pixels and up to 24 simple tags, class names or IDs. Files over 16 KiB, unknown fields and invalid selectors are ignored. Use trusted manifests because styles can hide information. The site can override styles or block them with its content policy. Custom manifests are unavailable in private or temporary sessions.

// Draws the ```mermaid blocks. GitHub does the same when it shows the .md files.
// Without a network the text of the diagram stays, which can be read, too.
(async () => {
    const blocks = document.querySelectorAll('code.language-mermaid');
    if (!blocks.length) return;
    const { default: mermaid } = await import('https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.esm.min.mjs');
    mermaid.initialize({ startOnLoad: false, theme: 'neutral' });
    for (const code of blocks) {
        const pre = document.createElement('pre');
        pre.className = 'mermaid';
        pre.textContent = code.textContent;
        // mdbook puts buttons next to the code; they go, too
        code.closest('pre').replaceWith(pre);
    }
    await mermaid.run({ querySelector: 'pre.mermaid' });
})();

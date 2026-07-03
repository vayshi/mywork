const fs = require('fs');
const path = require('path');

const distDir = path.join(__dirname, '..', 'dist');

function walkDir(dir) {
  const files = fs.readdirSync(dir);
  for (const file of files) {
    const fullPath = path.join(dir, file);
    const stat = fs.statSync(fullPath);
    if (stat.isDirectory()) {
      walkDir(fullPath);
    } else if (file.endsWith('.html')) {
      let html = fs.readFileSync(fullPath, 'utf-8');
      // Remove crossorigin attributes (breaks Tauri v2 embedded protocol)
      html = html.replace(/\s*crossorigin(?:\s*=\s*"[^"]*")?\s*/g, ' ');
      // Remove modulepreload links (not needed in Tauri)
      html = html.replace(/<link rel="modulepreload"[^>]*>/g, '');
      // Cleanup double spaces
      html = html.replace(/\s{2,}/g, ' ');
      fs.writeFileSync(fullPath, html);
      console.log('Patched:', file);
    }
  }
}

walkDir(distDir);

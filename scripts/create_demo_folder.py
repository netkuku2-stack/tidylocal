"""Build a realistic messy Downloads folder for TidyLocal demos and recordings.

Usage:
    python3 scripts/create_demo_folder.py            # (re)create demo-sandbox/Messy_Downloads
    python3 scripts/create_demo_folder.py --keep     # keep existing folder, overwrite files

Contents (17 files, ~1.5 MB):
    scan_0042.pdf                    invoice text (Finance)
    receipt_2026-02-18.pdf           receipt text (Finance)
    report.pdf                       quarterly report text
    report (1).pdf                   byte-identical duplicate of report.pdf
    contract_draft_final_v2.docx     service agreement (Legal)
    resume_final_v3.docx             resume (Career)
    IMG_20260315_1420.jpg            EXIF: 2026-03-15 14:20, Canon EOS R6
    IMG_20260402_0912.jpg            EXIF: 2026-04-02 09:12, iPhone 15 Pro
    IMG_4821.jpg                     EXIF: 2026-03-21 16:05, Canon EOS R6 (camera-roll name)
    screenshot_2026-05-11_at_10.42.15.png   dark UI screenshot
    expenses_2026.csv                expense export
    notes_meeting.txt                1:1 notes
    lecture_notes_week3.md           markdown notes
    config_backup.json               developer config
    project-backup.zip               zip with a small script inside
    setup_installer.exe              harmless placeholder, NOT a real executable
    ubuntu-24.04.iso.crdownload      partial download the watcher should ignore

Requires only Pillow (already used by the icon/banner scripts).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import shutil
import struct
import zipfile
import zlib
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[1]
SANDBOX = ROOT / "demo-sandbox"
TARGET = SANDBOX / "Messy_Downloads"


# --------------------------------------------------------------------------- #
# Minimal valid PDF with real, extractable text (Helvetica / Tj / T*)
# --------------------------------------------------------------------------- #
def _pdf_escape(text: str) -> str:
    return text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def make_pdf(path: Path, lines: list[str]) -> None:
    """Write a single-page PDF whose text stream lopdf::extract_text can read."""
    content_lines = ["BT", "/F1 12 Tf", "60 780 Td", "18 TL"]
    for index, line in enumerate(lines):
        size = 16 if index == 0 else 11
        content_lines.append(f"/F1 {size} Tf")
        content_lines.append(f"({_pdf_escape(line)}) Tj T*")
    content_lines.append("ET")
    stream = "\n".join(content_lines).encode("latin-1", errors="replace")

    objects: list[bytes] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"\nendstream",
    ]

    output = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = [0]
    for number, body in enumerate(objects, start=1):
        offsets.append(len(output))
        output += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"

    xref_at = len(output)
    output += f"xref\n0 {len(objects) + 1}\n".encode()
    output += b"0000000000 65535 f \n"
    for offset in offsets[1:]:
        output += f"{offset:010d} 00000 n \n".encode()
    output += (
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n"
    ).encode()
    path.write_bytes(bytes(output))


# --------------------------------------------------------------------------- #
# Minimal valid DOCX (zip + OOXML) — read by TidyLocal's zip/text extractor
# --------------------------------------------------------------------------- #
def _xml_escape(text: str) -> str:
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def make_docx(path: Path, title: str, paragraphs: list[str]) -> None:
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="word/document.xml"/>'
        "</Relationships>"
    )
    body = [f"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>{_xml_escape(title)}</w:t></w:r></w:p>"]
    for paragraph in paragraphs:
        body.append(f"<w:p><w:r><w:t>{_xml_escape(paragraph)}</w:t></w:r></w:p>")
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        "<w:body>" + "".join(body) + '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>'
        "</w:body></w:document>"
    )
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


# --------------------------------------------------------------------------- #
# Hand-built EXIF (TIFF little-endian) so kamadak-exif sees DateTimeOriginal
# --------------------------------------------------------------------------- #
def build_exif_tiff(model: str, datetime_original: str, datetime_digitized: str | None = None) -> bytes:
    """Return a TIFF block with IFD0 (Model, DateTime) and ExifIFD (DateTimeOriginal)."""
    datetime_digitized = datetime_digitized or datetime_original
    model_bytes = model.encode("ascii") + b"\x00"
    dt_bytes = datetime_original.encode("ascii") + b"\x00"
    dt_digitized = datetime_digitized.encode("ascii") + b"\x00"

    # IFD0: Model (0x0110), DateTime (0x0132), ExifIFDPointer (0x8769)
    ifd0_entries = 3
    ifd0_offset = 8
    ifd0_size = 2 + ifd0_entries * 12 + 4
    extra_offset = ifd0_offset + ifd0_size

    model_offset = extra_offset
    dt_offset = model_offset + len(model_bytes)
    exif_ifd_offset = dt_offset + len(dt_bytes)
    if exif_ifd_offset % 2:
        exif_ifd_offset += 1

    # ExifIFD: DateTimeOriginal (0x9003), DateTimeDigitized (0x9004)
    exif_entries = 2
    exif_ifd_size = 2 + exif_entries * 12 + 4
    exif_data_offset = exif_ifd_offset + exif_ifd_size
    dto_offset = exif_data_offset
    dtd_offset = dto_offset + len(dt_bytes)

    def entry(tag: int, typ: int, count: int, value: int | bytes) -> bytes:
        if isinstance(value, bytes):
            return struct.pack("<HHI", tag, typ, count) + value
        return struct.pack("<HHII", tag, typ, count, value)

    tiff = bytearray()
    tiff += b"II*\x00" + struct.pack("<I", ifd0_offset)

    # IFD0
    tiff += struct.pack("<H", ifd0_entries)
    tiff += entry(0x0110, 2, len(model_bytes), model_offset)
    tiff += entry(0x0132, 2, len(dt_bytes), dt_offset)
    tiff += entry(0x8769, 4, 1, exif_ifd_offset)
    tiff += struct.pack("<I", 0)  # no next IFD

    # Extra data for IFD0
    assert len(tiff) == model_offset
    tiff += model_bytes
    tiff += dt_bytes
    while len(tiff) < exif_ifd_offset:
        tiff += b"\x00"

    # ExifIFD
    assert len(tiff) == exif_ifd_offset
    tiff += struct.pack("<H", exif_entries)
    tiff += entry(0x9003, 2, len(dt_bytes), dto_offset)
    tiff += entry(0x9004, 2, len(dt_digitized), dtd_offset)
    tiff += struct.pack("<I", 0)

    # Extra data for ExifIFD
    assert len(tiff) == exif_data_offset
    tiff += dt_bytes
    tiff += dt_digitized
    return bytes(tiff)


def save_exif_jpeg(path: Path, model: str, dt_original: str, palette: tuple[int, int, int], seed: int) -> None:
    """Generate a stylised 1600x1200 photo-like gradient and embed real EXIF."""
    rng = random.Random(seed)
    width, height = 1600, 1200
    image = Image.new("RGB", (width, height))
    pixels = image.load()
    r0, g0, b0 = palette
    horizon = int(height * (0.55 + rng.uniform(-0.08, 0.08)))
    for y in range(height):
        if y < horizon:
            # Sky: palette → warm cream near horizon
            t = y / max(1, horizon)
            r = int(r0 + (255 - r0) * t * 0.85)
            g = int(g0 + (214 - g0) * t * 0.85)
            b = int(b0 + (170 - b0) * t * 0.85)
        else:
            # Ground: dark violet-teal → near black
            t = (y - horizon) / max(1, height - horizon)
            r = int(58 * (1 - t) + 14 * t)
            g = int(52 * (1 - t) + 16 * t)
            b = int(96 * (1 - t) + 28 * t)
        for x in range(0, width, 4):
            shade = int(((x / width) - 0.5) * 18)
            for dx in range(4):
                pixels[x + dx, y] = (
                    max(0, min(255, r + shade)),
                    max(0, min(255, g + shade)),
                    max(0, min(255, b + shade)),
                )

    # Sun / moon disc
    draw = ImageDraw.Draw(image, "RGBA")
    cx = rng.randint(300, width - 300)
    cy = int(horizon * 0.5)
    radius = rng.randint(70, 110)
    for step in range(radius, 0, -4):
        alpha = int(140 * (1 - step / radius) ** 0.6)
        draw.ellipse((cx - step, cy - step, cx + step, cy + step), fill=(255, 238, 210, alpha))
    draw.ellipse((cx - radius // 2, cy - radius // 2, cx + radius // 2, cy + radius // 2), fill=(255, 248, 232, 240))
    # Mountain ridge silhouette
    ridge = [(0, horizon)]
    x = 0
    while x < width:
        x += rng.randint(80, 160)
        ridge.append((min(width, x), horizon - rng.randint(20, 150)))
    ridge += [(width, horizon), (width, height), (0, height)]
    draw.polygon(ridge, fill=(20, 22, 38, 255))

    image = image.filter(ImageFilter.GaussianBlur(1.1))

    tiff = build_exif_tiff(model, dt_original)
    exif_payload = b"Exif\x00\x00" + tiff
    image.save(path, "JPEG", quality=86, optimize=True, exif=exif_payload)


# --------------------------------------------------------------------------- #
# Other assets
# --------------------------------------------------------------------------- #
def make_screenshot(path: Path) -> None:
    """Dark, UI-looking 1280x800 PNG."""
    width, height = 1280, 800
    image = Image.new("RGB", (width, height), (15, 17, 23))
    draw = ImageDraw.Draw(image)
    try:
        bold = ImageFont.truetype("C:/Windows/Fonts/segoeuib.ttf", 30)
        small = ImageFont.truetype("C:/Windows/Fonts/segoeui.ttf", 16)
        mono = ImageFont.truetype("C:/Windows/Fonts/consola.ttf", 14)
    except OSError:
        bold = small = mono = ImageFont.load_default()

    # Sidebar
    draw.rectangle((0, 0, 220, height), fill=(20, 22, 30))
    draw.rounded_rectangle((20, 24, 44, 48), radius=8, fill=(124, 107, 245))
    draw.text((54, 26), "TidyLocal", font=small, fill=(237, 238, 246))
    for i, label in enumerate(["Organize", "Watch Mode", "History & Undo", "Settings"]):
        y = 100 + i * 46
        if i == 0:
            draw.rounded_rectangle((12, y - 8, 208, y + 28), radius=10, fill=(35, 38, 56))
        draw.ellipse((26, y + 3, 38, y + 15), fill=(124, 107, 245) if i == 0 else (72, 80, 104))
        draw.text((50, y), label, font=small, fill=(237, 238, 246) if i == 0 else (140, 148, 176))

    # Main card
    draw.rounded_rectangle((260, 90, 1220, 730), radius=20, fill=(24, 27, 36), outline=(45, 51, 67))
    draw.text((296, 122), "Dry-run preview", font=bold, fill=(237, 238, 246))
    draw.text((296, 166), "Nothing moves until you click Apply", font=small, fill=(110, 118, 145))
    rows = [
        ("scan_0042.pdf", "2026-03 Invoice - Acme Cloud.pdf", "Finance/2026", "96%"),
        ("IMG_20260315_1420.jpg", "2026-03-15 IMG 1420 - Canon EOS R6.jpg", "Photos/2026/2026-03", "94%"),
        ("report (1).pdf", "Duplicate of report.pdf", "Move to Trash", "dup"),
        ("notes_meeting.txt", "2026-05-04 Meeting Notes - Product Sync.txt", "Documents/Notes", "91%"),
    ]
    for i, (old, new, folder, conf) in enumerate(rows):
        y = 226 + i * 112
        draw.rounded_rectangle((294, y, 1186, y + 92), radius=14, fill=(30, 33, 45), outline=(48, 54, 72))
        draw.rounded_rectangle((314, y + 20, 358, y + 64), radius=10, fill=(38, 42, 58))
        draw.text((372, y + 16), old, font=mono, fill=(110, 118, 145))
        draw.text((372, y + 38), new, font=small, fill=(237, 238, 246))
        draw.rounded_rectangle((372, y + 62, 372 + 12 * len(folder) + 20, y + 84), radius=10, fill=(40, 35, 78))
        draw.text((382, y + 65), folder, font=mono, fill=(162, 150, 255))
        tone = (255, 138, 128) if conf == "dup" else (116, 226, 168)
        draw.rounded_rectangle((1124, y + 16, 1170, y + 40), radius=12, fill=(30, 34, 46), outline=tone)
        draw.text((1134, y + 19), conf, font=mono, fill=tone)

    image.save(path, "PNG", optimize=True)


def make_zip(path: Path) -> None:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr(
            "project-backup/README.txt",
            "Backup of the tidy-scripts project taken 2026-05-02.\nRun main.py to export reports.\n",
        )
        archive.writestr(
            "project-backup/src/main.py",
            '"""Export monthly totals."""\n\n\ndef main() -> None:\n    print("hello from backup")\n\n\nif __name__ == "__main__":\n    main()\n',
        )
        archive.writestr(
            "project-backup/requirements.txt",
            "requests==2.32.3\nrich==13.9.4\n",
        )


def make_fake_exe(path: Path) -> None:
    """Harmless placeholder with an .exe name. NOT a valid executable."""
    header = b"MZ" + b"\x00" * 62
    message = (
        b"\nTidyLocal demo placeholder - this is NOT a real installer.\n"
        b"Safe to delete. Used only to demonstrate archive/installer categorization.\n"
    )
    padding = bytes((i * 37) % 251 for i in range(2048))
    path.write_bytes(header + message + padding)


def make_csv(path: Path) -> None:
    rows = [
        "date,vendor,category,amount_usd,receipt",
        "2026-01-08,Acme Cloud,Hosting,120.00,scan_0031.pdf",
        "2026-02-18,Northwind Coffee,Meals,18.40,receipt_2026-02-18.pdf",
        "2026-03-02,Acme Cloud,Hosting,1240.00,scan_0042.pdf",
        "2026-03-21,Paper Supply Co,Office,86.25,scan_0049.pdf",
        "2026-04-09,Font Foundry,Software,49.00,receipt_2026-04-09.pdf",
    ]
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")


def create_all(target: Path) -> list[Path]:
    target.mkdir(parents=True, exist_ok=True)
    created: list[Path] = []

    # 1. Invoice PDF — triggers "Invoice" keyword + 2026-03 date
    make_pdf(
        target / "scan_0042.pdf",
        [
            "INVOICE",
            "Acme Cloud Services, Inc.",
            "Invoice Number: INV-2042",
            "Invoice Date: 2026-03-02",
            "Due Date: 2026-03-31",
            "",
            "Bill To: Ermiyas Chane",
            "Description: Cloud compute - March 2026",
            "Amount Due: $1,240.00",
            "Payment Terms: Net 30",
            "Thank you for your business.",
        ],
    )
    created.append(target / "scan_0042.pdf")

    # 2. Receipt PDF
    make_pdf(
        target / "receipt_2026-02-18.pdf",
        [
            "RECEIPT",
            "Northwind Coffee Roasters",
            "Date: 2026-02-18",
            "Order #: 88213",
            "Latte $5.50",
            "Cold Brew $4.75",
            "Croissant $4.25",
            "Subtotal $14.50",
            "Tax $0.90",
            "Total Paid $15.40",
            "Paid with Visa ending 4412",
        ],
    )
    created.append(target / "receipt_2026-02-18.pdf")

    # 3. report.pdf + byte-identical duplicate "report (1).pdf"
    make_pdf(
        target / "report.pdf",
        [
            "Q1 2026 Financial Report",
            "Prepared for the Board of Directors",
            "Report Date: 2026-04-12",
            "Revenue: $182,400",
            "Operating Expenses: $131,250",
            "Net Profit: $51,150",
            "Summary: Revenue grew 18 percent quarter over quarter.",
            "Outlook: Continued growth expected through Q2 2026.",
        ],
    )
    shutil.copyfile(target / "report.pdf", target / "report (1).pdf")
    created += [target / "report.pdf", target / "report (1).pdf"]

    # 4. Contract DOCX
    make_docx(
        target / "contract_draft_final_v2.docx",
        "SERVICE AGREEMENT",
        [
            "This Contract is entered into on 2026-02-27 between TidyLocal Labs and Northwind Consulting.",
            "Scope of Services: Software consulting and local-first desktop application review.",
            "Term: Twelve months, renewable by written notice.",
            "Payment: Net 30 days following each invoice.",
            "Confidentiality: All source materials remain confidential.",
            "Signed: Ermiyas Chane, Founder",
        ],
    )
    created.append(target / "contract_draft_final_v2.docx")

    # 5. Resume DOCX
    make_docx(
        target / "resume_final_v3.docx",
        "Ermiyas Chane - Resume",
        [
            "Software Engineer | Rust, TypeScript, Systems",
            "Email: ermiyaschane@outlook.com",
            "Experience: Desktop applications, local-first tools, and developer utilities.",
            "Skills: Rust, Tauri, React, TypeScript, SQLite, Linux and Windows internals.",
            "Education: B.Sc. Computer Science.",
        ],
    )
    created.append(target / "resume_final_v3.docx")

    # 6-7. EXIF JPEGs (different cameras, months and palettes)
    save_exif_jpeg(
        target / "IMG_20260315_1420.jpg",
        model="Canon EOS R6",
        dt_original="2026:03:15 14:20:00",
        palette=(96, 140, 214),
        seed=42,
    )
    created.append(target / "IMG_20260315_1420.jpg")
    save_exif_jpeg(
        target / "IMG_20260402_0912.jpg",
        model="iPhone 15 Pro",
        dt_original="2026:04:02 09:12:00",
        palette=(214, 128, 108),
        seed=77,
    )
    created.append(target / "IMG_20260402_0912.jpg")
    save_exif_jpeg(
        target / "IMG_4821.jpg",
        model="Canon EOS R6",
        dt_original="2026:03:21 16:05:00",
        palette=(112, 168, 128),
        seed=99,
    )
    created.append(target / "IMG_4821.jpg")

    # 8. Screenshot PNG
    make_screenshot(target / "screenshot_2026-05-11_at_10.42.15.png")
    created.append(target / "screenshot_2026-05-11_at_10.42.15.png")

    # 9. CSV export
    make_csv(target / "expenses_2026.csv")
    created.append(target / "expenses_2026.csv")

    # 10. Plain text notes
    (target / "notes_meeting.txt").write_text(
        "Meeting Notes - 2026-05-04 Product Sync\n"
        "Attendees: Ermiyas, Maya, Jordan\n\n"
        "1. TidyLocal v0.1.0 launch checklist is on track for next Friday.\n"
        "2. Demo recording: show Rules tier first, then Local AI with llama3.2.\n"
        "3. Watch mode test: verify .crdownload files are ignored until finished.\n"
        "4. Action item: Maya drafts the Reddit launch post for r/selfhosted.\n",
        encoding="utf-8",
    )
    created.append(target / "notes_meeting.txt")

    # 11. Markdown lecture notes
    (target / "lecture_notes_week3.md").write_text(
        "# Lecture Notes - Week 3: File Systems\n\n"
        "## Syllabus topics\n"
        "- Inodes, directory entries and hard links\n"
        "- Journaling and crash consistency\n"
        "- Case sensitivity across Windows, macOS and Linux\n\n"
        "## Assignment reminder\n"
        "Assignment 3 is due 2026-03-20. Submit the report as PDF.\n",
        encoding="utf-8",
    )
    created.append(target / "lecture_notes_week3.md")

    # 12. JSON config
    (target / "config_backup.json").write_text(
        json.dumps(
            {
                "app": "tidy-scripts",
                "version": "0.3.1",
                "backupCreated": "2026-05-02T18:31:00Z",
                "settings": {
                    "theme": "dark",
                    "concurrency": 4,
                    "watchFolders": ["C:/Users/me/Downloads"],
                },
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    created.append(target / "config_backup.json")

    # 13. ZIP backup
    make_zip(target / "project-backup.zip")
    created.append(target / "project-backup.zip")

    # 14. Placeholder installer
    make_fake_exe(target / "setup_installer.exe")
    created.append(target / "setup_installer.exe")

    # 15. Partial download — must be ignored by Watch Mode until finished
    (target / "ubuntu-24.04.iso.crdownload").write_bytes(b"\x00\x01\x02partial-download-in-progress" + bytes(512))
    created.append(target / "ubuntu-24.04.iso.crdownload")

    return created


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser(description="Create the TidyLocal demo sandbox folder")
    parser.add_argument("--keep", action="store_true", help="keep existing files instead of resetting")
    args = parser.parse_args()

    if not args.keep and TARGET.exists():
        shutil.rmtree(TARGET)

    files = create_all(TARGET)

    print(f"Created {len(files)} files in {TARGET}")
    total = 0
    for path in sorted(TARGET.iterdir()):
        if path.is_file():
            size = path.stat().st_size
            total += size
            print(f"  {size / 1024:8.1f} KB  {path.name}")
    print(f"Total: {total / 1024:.1f} KB")

    # Verify EXIF survives a round-trip through Pillow and report duplicate hashes.
    for name in ("IMG_20260315_1420.jpg", "IMG_20260402_0912.jpg", "IMG_4821.jpg"):
        with Image.open(TARGET / name) as image:
            exif = image.getexif()
            exif_ifd = exif.get_ifd(0x8769)
            print(
                f"EXIF {name}: model={exif.get(0x0110)!r} datetime={exif.get(0x0132)!r} "
                f"DateTimeOriginal={exif_ifd.get(0x9003)!r}"
            )
    report_hash = sha256(TARGET / "report.pdf")
    duplicate_hash = sha256(TARGET / "report (1).pdf")
    assert report_hash == duplicate_hash, "duplicate pair must be byte-identical"
    print(f"Duplicate pair confirmed: sha256 {report_hash[:16]}...")

    readme = SANDBOX / "README.md"
    readme.write_text(
        "# TidyLocal Demo Sandbox\n\n"
        "`Messy_Downloads/` is a generated, self-contained sample folder for demos and recordings.\n"
        "It is listed in `.gitignore` and can be recreated at any time:\n\n"
        "```bash\n"
        "python3 scripts/create_demo_folder.py\n"
        "```\n\n"
        "## What's inside\n\n"
        "- **Invoices / receipts** (`scan_0042.pdf`, `receipt_2026-02-18.pdf`) — real text PDFs.\n"
        "- **Duplicate pair** (`report.pdf`, `report (1).pdf`) — byte-identical, flagged by SHA-256.\n"
        "- **EXIF photos** (`IMG_20260315_1420.jpg`, `IMG_20260402_0912.jpg`, `IMG_4821.jpg`) — real EXIF tags\n"
        "  (`DateTimeOriginal`, camera `Model`) for zero-AI `Photos/YYYY/YYYY-MM/` sorting.\n"
        "- **Office docs** (`contract_draft_final_v2.docx`, `resume_final_v3.docx`) — valid OOXML zips.\n"
        "- **Misc** — screenshot PNG, CSV, notes, markdown lecture notes, JSON config, ZIP backup.\n"
        "- **`setup_installer.exe`** — a harmless text placeholder, *not* a real executable.\n"
        "- **`ubuntu-24.04.iso.crdownload`** — partial download that Watch Mode ignores.\n\n"
        "Reset the folder before every demo run so the file count stays at 17.\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()

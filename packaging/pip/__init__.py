"""Runs the OxiMD programs that come with this package."""

import os
import subprocess
import sys
import sysconfig
import tempfile
from importlib.metadata import version
from pathlib import Path

__all__ = ["convert", "__version__"]
__version__ = version("oximd")


def convert(input_path, output_path=None):
    """Convert a document and return its Markdown."""
    with tempfile.TemporaryDirectory() as folder:
        output = Path(output_path or Path(folder, "document.md"))
        command = [program("oximd"), str(input_path), "-o", str(output)]
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
        return output.read_text(encoding="utf-8")


def run(name):
    sys.exit(subprocess.call([program(name), *sys.argv[1:]]))


def program(name):
    user_scheme = sysconfig.get_preferred_scheme("user")
    folders = [
        sysconfig.get_path("scripts"),
        sysconfig.get_path("scripts", user_scheme),
        Path(__file__).parents[1] / "bin",
    ]
    file = f"{name}.exe" if os.name == "nt" else name
    for folder in folders:
        path = Path(folder, file)
        if path.is_file():
            return str(path)
    raise FileNotFoundError(f"{file} is not in {', '.join(map(str, folders))}")

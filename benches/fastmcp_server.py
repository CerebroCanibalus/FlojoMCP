"""
FastMCP benchmark server — mirrors FlojoMCP bench server tools for fair comparison.

Usage:
    fastmcp run fastmcp_server.py
    # or
    python -m fastmcp run fastmcp_server.py
"""

import asyncio
from fastmcp import FastMCP

mcp = FastMCP("bench-server")

# ---------------------------------------------------------------------------
# Tools (mirror FlojoMCP bench server)
# ---------------------------------------------------------------------------


@mcp.tool()
async def add(a: float, b: float) -> float:
    """Add two numbers."""
    return a + b


@mcp.tool()
async def echo(msg: str) -> str:
    """Echo input."""
    return msg


@mcp.tool()
async def fetch(delay_ms: float) -> str:
    """Simulate I/O-bound work."""
    await asyncio.sleep(delay_ms / 1000.0)
    return "done"


# ---------------------------------------------------------------------------
# Resources
# ---------------------------------------------------------------------------


@mcp.resource("calc://result/{id}")
async def calc_resource(id: str) -> str:
    """Cached calculation result."""
    return f"Result for {id}"


# ---------------------------------------------------------------------------
# Prompts
# ---------------------------------------------------------------------------


@mcp.prompt()
async def help(topic: str) -> str:
    """Help message."""
    return f"Help about {topic}"


if __name__ == "__main__":
    mcp.run()

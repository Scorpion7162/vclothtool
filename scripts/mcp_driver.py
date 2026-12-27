"""One JSON tool call per process for packaged MCP regression tests."""
import base64
import json
import os
import subprocess


def mcp_client(exe, *, timeout, capture_stderr=False, env=None, cwd=None):
    """Use the caller's executable path. Pass reject=True or an expected error substring."""
    if not __debug__:
        raise RuntimeError("MCP tests require assertions. Run without -O and unset PYTHONOPTIMIZE.")

    def call(tool, reject=False, **arguments):
        request = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name=tool, arguments=arguments))
        output = subprocess.check_output(
            [str(exe), "--mcp"], input=(json.dumps(request, default=os.fspath) + "\n").encode(),
            env=env, cwd=cwd,
            stderr=subprocess.PIPE if capture_stderr else None, timeout=timeout)
        response = json.loads(output)
        assert "error" not in response, response
        assert type(response.get("id")) is int and response["id"] == request["id"], response
        result = response["result"]
        if reject is False or reject is None:
            assert result.get("isError", False) is False, result
            entry = result["content"][0]
            if entry.get("type") == "image":
                assert entry["mimeType"] == "image/png"
                return base64.b64decode(entry["data"], validate=True)
            return json.loads(entry["text"])

        assert result.get("isError") is True, result
        text = result["content"][0]["text"]
        assert isinstance(text, str) and text, result
        if reject is True:
            return
        assert reject and reject in text, (reject, result)
        return result

    return call

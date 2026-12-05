// Frame transport for the same Rust MCP server used by OpenCADStudio --mcp.
(() => {
  const flags = new URLSearchParams(location.search);
  if (flags.get('embed') !== '1' || flags.get('automation') !== '1') return;
  const connections = new Map();
  window.addEventListener('message', event => {
    const {source, type, message, connection = 'host'} = event.data || {};
    if (event.source !== parent || event.origin !== location.origin ||
        source !== 'opencadstudio-host' || type !== 'ocs:mcp' || typeof connection !== 'string') return;
    let peer = connections.get(connection);
    if (event.data.close) {
      connections.delete(connection);
      if (peer) {
        peer.closed = true;
        if (peer.current !== undefined) peer.server?.cancel(JSON.stringify(peer.current));
        peer.queue.finally(() => peer.server?.free());
      }
      return;
    }
    if (message?.jsonrpc !== '2.0' || typeof message.method !== 'string') return;
    if (!peer) {
      if (message.method !== 'initialize' || connections.size >= 16) return;
      peer = {queue: Promise.resolve()};
      connections.set(connection, peer);
    }
    if (message.method === 'notifications/cancelled') peer.server?.cancel(JSON.stringify(message.params?.requestId));
    peer.queue = peer.queue.then(async () => {
      await window.ocsControl.ready;
      if (peer.closed) return;
      peer.current = message.id;
      peer.server ??= new window.wasmBindings.BrowserMcpServer();
      const json = await peer.server.dispatch(JSON.stringify(message));
      peer.current = undefined;
      if (json && !peer.closed) parent.postMessage({source:'opencadstudio-embed',type:'ocs:mcp-result',connection,response:JSON.parse(json)}, event.origin);
    }).catch(error => {
      if (message.id !== undefined) parent.postMessage({source:'opencadstudio-embed',type:'ocs:mcp-result',connection,
        response:{jsonrpc:'2.0',id:message.id,error:{code:-32603,message:String(error.message || error)}}},event.origin);
    });
  });
})();

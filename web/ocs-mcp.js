// Frame transport for the same Rust MCP server used by OpenCADStudio --mcp.
(() => {
  const flags = new URLSearchParams(location.search);
  if (flags.get('embed') !== '1' || flags.get('automation') !== '1') return;
  // Private upload operations used before an assistant is involved, including
  // a direct vector PDF import. MCP discovery and dispatch are independent.
  const uploadOps = new Set(['state','query','pdf_page','image_source','sysvar','run','conversion_audit','xdata_set']);
  window.addEventListener('message', async event => {
    const {source,type,id,request} = event.data || {};
    if (event.origin !== location.origin || event.source !== parent || source !== 'opencadstudio-host' ||
        type !== 'ocs:control' || typeof id !== 'string') return;
    const message = {source:'opencadstudio-embed',type:'ocs:control-result',id};
    try {
      if (!uploadOps.has(request?.op)) throw Error('Unsupported host conversion operation.');
      const api = await window.ocsControl.ready;
      message.reply = await api.request(request);
    } catch (error) { message.error = String(error.message || error); }
    parent.postMessage(message,event.origin);
  });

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

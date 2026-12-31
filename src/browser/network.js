(()=>{
 const id='nexora-network-report';
 const prior=document.getElementById(id);if(prior){prior.remove();return}
 const host=document.createElement('div');host.id=id;
 host.style.cssText='all:initial;position:fixed;bottom:10px;right:10px;z-index:2147483647';
 const root=host.attachShadow({mode:'closed'});
 root.innerHTML='<style>section{background:#191d25;color:#f8f9fd;font:13px Segoe UI;padding:16px;border-radius:12px;box-shadow:0 8px 38px #0005;max-width:90vw}header{display:flex;gap:10px;align-items:center;margin-bottom:12px}button,input{color:inherit;background:#303744;padding:6px;border:1px solid #555d70;border-radius:6px}div{max-height:40vh;overflow:auto}td,th{padding:6px;text-align:left;border-bottom:1px solid #343a46;max-width:42vw;overflow-wrap:anywhere}</style><section role="dialog" aria-label="Network inspector"><header><strong>Network</strong><input type="search" placeholder="Filter requests" aria-label="Filter requests"><button>Refresh</button><button>Close</button></header><div><table><thead><tr><th>Request</th><th>Type</th><th>ms</th><th>KiB</th></tr></thead><tbody></tbody></table></div><p>Latest 250 resource timings · Query strings omitted · — means unavailable or cached</p></section>';
 const [refresh,close]=root.querySelectorAll('button'),search=root.querySelector('input'),body=root.querySelector('tbody');
 const render=()=>{
 body.replaceChildren();
 for(const r of performance.getEntriesByType('resource').slice(-250).reverse()){
 let u;try{u=new URL(r.name)}catch{continue}
 if(!/^https?:$/.test(u.protocol))continue;
 const name=u.host+u.pathname;if(!name.toLowerCase().includes(search.value.toLowerCase()))continue;
 const row=body.insertRow();for(const value of [name.slice(0,250),r.initiatorType,Math.round(r.duration),r.transferSize?(r.transferSize/1024).toFixed(1):'—'])row.insertCell().textContent=value;
 }
 };
 refresh.onclick=search.oninput=render;close.onclick=()=>host.remove();host.onkeydown=e=>{if(e.key==='Escape')host.remove()};
 document.documentElement.append(host);render();search.focus();
})();
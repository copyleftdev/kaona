(() => {
  "use strict";
  const fabric="danielmiessler/Fabric", grafana="grafana/xk6-output-prometheus-remote", linux="torvalds/linux";
  const git=(repo,hash,label,type="commit")=>({label,hash,url:type==="commit"?
    `https://github.com/${repo}/commit/${hash}`:`https://api.github.com/repos/${repo}/git/${type}/${hash}`});
  const extract=(key,label)=>({label:label+" · SHA-256",hash:evidenceDigests[key],url:"./evidence/"+key+".json"});
  const migration=git(grafana,"626fcaa29567fa950106a9c3d4050a20821907a5","Migration commit");
  const testBlob=git(grafana,"c6da9af4027a1291bc46af6a59756a19ca95eb01","Mapping test blob","blobs");
  const intro=git(fabric,"c06c94f8b868ec4b1b3d696f7459921eead41891","Introduction commit");
  const linuxPatch=git(linux,"e41fb09b2fa15db095d3ee981299f488d7b48dfe","Linux patch commit");
  const build=git(fabric,"02864bed296859c6e37447ac28adc45cdec1140b","PR 2353 merge");
  const review=git(fabric,"96070f6f39578122cc42d8e69e510c33f9e5051c","PR 1517 merge");
  const rewrite=git(fabric,"7399d844463d811feff78940373c8b9037276640","Go transition");
  const patterns=git(fabric,"6883ac0f895d2d844e9e9792d71db0a1d08ec1b4","Patterns tree","trees");
  const move=git(fabric,"725c6f9327f8157f80a387a1e729306936808f9d","Layout merge");
  const bump=git(grafana,"7e717fbfd4609b6bf680c2f2658d926f0cda9f9f","Dependency change");
  const proofs={
    deletion:extract("test-deletion","Deletion record"), release:extract("release-traces","Release comparison"),
    roles:extract("patch-roles","Recorded roles"), suites:extract("check-suites","Captured suites"),
    reviews:extract("review-states","Captured reviews"), edges:extract("merge-edges","Event 401")
  };
  const stories = [
    {role:"Test engineers",kind:"Grafana · k6 extension",tool:"replay / history",beats:[
      ["The test disappeared.","The local trend accumulator and its test disappeared together. Kaona’s deletion record identifies the parent and the exact removed blob.",[["file","trend_test.go",35],["socket","removed",0]],[migration,proofs.deletion]],
      ["Two labels. One value.","The replacement mapping test used one sample of 1.0. Both p90 and p95 expected 1.0, so swapping the exported values would satisfy those assertions.",[["tower","sample 1",38],["tower","p90 = 1",38],["tower","p95 = 1",38]],[testBlob,migration]],
      ["Make a swap visible.","Proposed fixture based on that test: samples 2 and 10 give p90 of 9.2 and p95 of 9.6 under linear interpolation. This is a test design, not a historical run.",[["stack","2 and 10",28],["tower","p90 = 9.2",78],["tower","p95 = 9.6",83]],[testBlob]]]},
    {role:"Release engineers",kind:"Fabric · API documentation",tool:"trace-release",beats:[
      ["Pin the introduction.","Fabric introduced docs/swagger.json in commit c06c94f8. The trace identifies the file by its Git blob.",[["socket","absent",0],["file","swagger.json",48]],[intro,proofs.release]],
      ["Check the earlier tag.","At v1.4.349 the tagged tree lacked the file and the introducing commit was outside its ancestry.",[["tag","v1.4.349",26],["socket","absent",0]],[git(fabric,"833b09081ef6b4dac2d5c50844820d9aa203d402","Earlier tag tip"),proofs.release]],
      ["Find the release boundary.","At v1.4.350 the introducing commit was reachable and the file matched the original blob exactly.",[["tag","v1.4.350",26],["file","d456114f",48]],[git(fabric,"8a2d5f82f10f8a51ac8e2eff3b15719f44104a95","Later tag tip"),git(fabric,"d456114f02f1c97be7a8b98bcfcf71b461594f27","Swagger blob","blobs")]]]},
    {role:"Incident responders",kind:"Grafana · k6 dependency change",tool:"Git path comparison",beats:[
      ["Pin the baseline.","For a dependency-change investigation, start at the parent’s go.mod. It pins a v0.46.1 prerelease of k6.",[["file","go.mod",32],["tag","v0.46.1-pre",24]],[git(grafana,"724460a85cf95e65c9a57cd3a6d12cbf718094e7","Previous go.mod blob","blobs")]],
      ["Locate the upgrade.","Commit 7e717fbf changed the requirement to k6 v0.47.0. Compare the two module manifests at that boundary.",[["file","parent",25],["file","v0.47.0",55]],[bump,git(grafana,"2360ffb850c356b212ff82e2bc8f1e618cacf996","Updated go.mod blob","blobs")]],
      ["Bound the conclusion.","The commit identifies a source change to investigate. A deployment or incident record would be needed to establish when it ran or whether it caused an outage.",[["file","Git upgrade",55],["socket","runtime?",0]],[bump]]]},
    {role:"Open-source maintainers",kind:"Linux · input driver patch",tool:"developer-timeline --attribution",beats:[
      ["Open the input patch.","Commit e41fb09b changed ALPS touchpad behavior. Its Git record retains both author and committer fields.",[["file","ALPS patch",42]],[linuxPatch]],
      ["Separate the roles.","Kaona event 1847 has one authored edge and one committed edge. The original commit records different names for the two roles.",[["plate","author",20],["plate","committer",32]],[linuxPatch,proofs.roles]],
      ["Count the sign-offs.","Three distinct sign-off edges cite this event. The message trailers document the sign-off claims; review activity needs separate evidence.",[["file","event 1847",42],["stack","3 sign-offs",42]],[proofs.roles,linuxPatch]]]},
    {role:"Build engineers",kind:"Fabric · merge checks",tool:"github-enrich --actions",beats:[
      ["Pin the merge.","The collected check suites belong to PR 2353’s merge commit. Pre-merge PR-head checks have a different scope.",[["fork","PR 2353",28],["file","02864bed",38]],[build,proofs.suites]],
      ["Read the completed runs.","Three GitHub Actions suites reported success: CodeQL, Go Build and the version/tag workflow. The captured record includes each run URL.",[["stack","3 completed",48],["tag","success",30]],[proofs.suites]],
      ["Keep queued checks visible.","Six of six suites were returned. Three were queued with no conclusion at capture time. Their eventual results remain unresolved here.",[["stack","3 successes",42],["stack","3 queued",42]],[proofs.suites,build]]]},
    {role:"Security reviewers",kind:"Fabric · PR review coverage",tool:"github-enrich",beats:[
      ["Bind review to revision.","The provider record for PR 1517 identifies merge commit 96070f6f. Use that identity to scope the review question.",[["tag","PR 1517",25],["fork","merge",38]],[review,proofs.reviews]],
      ["Inspect the state.","The captured review state is COMMENTED. A comment alone supplies no approval verdict.",[["stack","1 review",45],["file","COMMENTED",40]],[proofs.reviews]],
      ["Check completeness.","One submitted review was returned from a total of one. The provider reported no next page; this count covers the captured reviews connection only.",[["stack","1 returned",42],["tag","1 total",30]],[proofs.reviews,review]]]},
    {role:"Repository archivists",kind:"Fabric · prompt collection",tool:"tree identity",beats:[
      ["Fingerprint the collection.","Before the Go transition, the patterns directory had tree ID 6883ac0f. A tree identity covers entry names, modes and referenced objects.",[["stack","patterns",48],["tag","tree ID",26]],[patterns,git(fabric,"85e3a4d4850500033400f038648ede3ff6ca83ec","Pre-transition commit")]],
      ["Find the gap.","The transition removed the root patterns path. Its disappearance from one revision raises a preservation question.",[["fork","rewrite",30],["socket","no path",0]],[rewrite]],
      ["Verify the restoration.","Two first-parent commits later, the directory reappeared with the identical tree ID. That establishes continuity for all 199 recursive entries.",[["tag","old tree",30],["stack","199 entries",45],["tag","same ID",30]],[git(fabric,"0c684bd79fe447b8ce2bc0579fa88843c956ea13","Restoration commit"),patterns]]]},
    {role:"Developers using AI",kind:"Fabric · citation walkthrough",tool:"read_graph / read_event",beats:[
      ["Ask for the citation.","Fabric graph event 401 contains a mentions_pr edge. Its commit is the merge for PR 1595.",[["fork","PR edge",32],["tag","event 401",25]],[proofs.edges,move]],
      ["Inspect the revision.","The merge moved patterns from the root to data/patterns. Follow the pinned commit to inspect the path change.",[["file","patterns",40],["file","data/patterns",40]],[move]],
      ["Verify the contents.","The old and new paths referenced tree 226f2b46. The identical tree is the evidence behind the claim that the directory’s contents survived the move.",[["stack","old tree",45],["stack","same tree",45]],[git(fabric,"226f2b46914ebcd88a22b937de87b25057677110","Moved patterns tree","trees"),move]]]}
  ];
  const $=id=>document.getElementById(id), canvas=$("case-canvas"), c=canvas.getContext("2d");
  const section=$("uses"), stage=section.firstElementChild, buttons=[...$("case-steps").children];
  const media=matchMedia("(prefers-reduced-motion: reduce)");
  let role=0, step=-1, animation=0, previous=0;
  const poly=(points,fill,stroke="#769f8d")=>{
    c.beginPath();points.forEach(([x,y],i)=>i?c.lineTo(x,y):c.moveTo(x,y));
    if(fill){c.closePath();c.fillStyle=fill;c.fill();}c.strokeStyle=stroke;c.stroke();
  };
  function tile(x,y,z,r,h,accent=false){
    const roof=[[x,y-z-r*.45],[x+r,y-z],[x,y-z+r*.45],[x-r,y-z]];
    const wall=(a,b)=>[roof[a],roof[b],[roof[b][0],roof[b][1]+h],[roof[a][0],roof[a][1]+h]];
    poly(wall(3,2),"#1a4038");poly(wall(2,1),"#102921");
    poly(roof,accent?"#684d30":"#345c4d",accent?"#ffc174":"#95d1af");
  }
  function object(type,x,y,h,lift,accent){
    const a=accent?"#ffc174":"#91ffcb";
    tile(x,y,0,43,5);
    if(type==="socket"){c.setLineDash([4,4]);poly([[x-23,y],[x,y-10],[x+23,y],[x,y+10]],null,a);c.setLineDash([]);return;}
    if(type==="tower"){
      tile(x,y,h,21,h,accent);
      for(let z=5;z<h-3;z+=6)poly([[x-16,y-z],[x,y-z+7],[x+16,y-z]],null,"#609680");
    } else if(type==="fork"){
      [[-18,-8],[18,-8],[0,12]].forEach(([dx,dy])=>{poly([[x,y],[x+dx,y+dy]],null,a);tile(x+dx,y+dy,h/2,8,h/2,accent);});
    } else {
      const layers=type==="stack"?4:type==="file"?3:1;
      for(let i=0;i<layers;i++)tile(x,y,5+(i+1)*h/layers+lift*i/layers,26,5,i===layers-1&&accent);
      if(type==="tag" || type==="file"){
        const z=5+h+lift*(layers-1)/layers;
        for(let j=0;j<3;j++)poly([[x-10+j*4,y-z-1+j*2],[x+4+j*4,y-z-7+j*2]],null,a);
      }
    }
  }
  function paint(time){
    const w=canvas.clientWidth,h=canvas.clientHeight;if(!w||!h)return;
    const dpr=Math.min(2,devicePixelRatio);if(canvas.width!==Math.round(w*dpr)||canvas.height!==Math.round(h*dpr)){canvas.width=Math.round(w*dpr);canvas.height=Math.round(h*dpr);}
    const t=media.matches?1:Math.min(1,(time-previous)/450);
    c.setTransform(dpr,0,0,dpr,0,0);c.clearRect(0,0,w,h);
    const scale=Math.min(w/490,h/245);c.translate(w/2,h/2);c.scale(scale,scale);
    for(let k=-7;k<=7;k++){
      poly([[-240,k*21-94],[240,k*21+94]],null,"#20342f");
      poly([[-240,k*21+94],[240,k*21-94]],null,"#20342f");
    }
    const nodes=stories[role].beats[step][2], spacing=139;
    nodes.forEach(([type,label,height],i)=>{
      const x=(i-(nodes.length-1)/2)*spacing,y=28+(i-(nodes.length-1)/2)*12;
      if(i<nodes.length-1)poly([[x+28,y+4],[x+64,y+19],[x+spacing-26,y+10]],null,"#e4ac66");
      object(type,x,y,height*(.75+.25*t),10*t,i===nodes.length-1);
      c.font="15px ui-monospace,monospace";c.textAlign="center";
      const tw=c.measureText(label).width;c.fillStyle="#080e11";c.fillRect(x-tw/2-4,y+29,tw+8,20);
      c.fillStyle=i===nodes.length-1?"#ffca87":"#d7e9db";c.fillText(label,x,y+44);
    });
    if(t<1)animation=requestAnimationFrame(paint);
  }
  function draw(){cancelAnimationFrame(animation);paint(performance.now());}
  function update(force=false){
    const range=Math.max(1,section.offsetHeight-stage.offsetHeight);
    const next=Math.max(0,Math.min(2,Math.round(-section.getBoundingClientRect().top/range*2)));
    if(next===step&&!force)return;
    step=next;previous=performance.now();const story=stories[role],[title,text,nodes,artifacts]=story.beats[step];
    $("case-title").textContent=title;$("case-text").textContent=text;$("case-kind").textContent=story.kind||"Illustrated workflow";
    $("case-proof").replaceChildren(...artifacts.map(({label,hash,url})=>{
      const link=document.createElement("a");
      link.href=url;link.target="_blank";link.rel="noopener";link.title=label+" · "+hash;
      const caption=document.createElement("span"), digest=document.createElement("code");
      caption.textContent=label;digest.textContent=hash;
      link.append(caption,digest);return link;
    }));
    $("case-tool").textContent=story.tool;$("case-page").textContent=(step+1)+" / 3";
    canvas.setAttribute("aria-label",title+" "+nodes.map(node=>node[1]).join(" → "));
    buttons.forEach((b,i)=>{b.setAttribute("aria-label",story.beats[i][0]);if(i===step)b.setAttribute("aria-current","step");else b.removeAttribute("aria-current");});
    draw();
  }
  function go(i,behavior){scrollTo({top:scrollY+section.getBoundingClientRect().top+(section.offsetHeight-stage.offsetHeight)*i/2,behavior});}
  stories.forEach((s,i)=>$("role").add(new Option(s.role,i)));
  $("role").onchange=()=>{role=Number($("role").value);go(0,"instant");update(true);};
  buttons.forEach((b,i)=>b.onclick=()=>go(i,media.matches?"instant":"smooth"));
  addEventListener("scroll",()=>update(),{passive:true});
  new ResizeObserver(()=>{update();draw();}).observe(canvas);
  media.addEventListener("change",draw);update(true);
})();

"use strict";
const canvas = document.querySelector("#city");
const ctx = canvas.getContext("2d");
const journey = document.querySelector("#journey");
const motion = document.querySelector("#motion");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const mint = "#91ffcb", amber = "#ffbd70";
let width, height, progress = 0, elapsed = reduced.matches ? 4 : 0;
let paused = reduced.matches, visible = true, last = 0, frame = 0;

// Distribute high-activity towers near the center; addresses are illustrative.
function noise(a, b) {
  const v = Math.sin(a * 73.13 + b * 15.71) * 19342.947;
  return v - Math.floor(v);
}
const lots = Array.from({ length: 64 }, (_, n) => ({ x: n % 8, y: n >> 3 }));
const radius = p => Math.hypot(p.x - 3.25, p.y - 3) + noise(p.x, p.y) * 2.5;
lots.sort((a, b) => radius(a) - radius(b));
const towers = study.days.map((row,i)=>({...lots[i], ...row, id:i, tall:10+25*Math.log1p(row.count)}));
const selected = towers.findIndex(t=>t.day===study.patch.day);
const focus = towers[selected];
const clamp = n=>Math.max(0,Math.min(1,n));
function ease(n){const t=clamp(n);return t*t*(3-2*t);}
const ordered = [...towers].sort((a, b) => a.x + a.y - b.x - b.y || a.x - b.x);
function point(x, y, z = 0) { return [400 + (x - y) * 39, 205 + (x + y) * 15 - z]; }
function path(points, fill, stroke, thickness = 1) {
  ctx.beginPath();
  points.forEach(([x, y], i) => i ? ctx.lineTo(x, y) : ctx.moveTo(x, y));
  if (fill) {ctx.closePath(); ctx.fillStyle = fill; ctx.fill();}
  if (stroke) {ctx.strokeStyle = stroke; ctx.lineWidth = thickness; ctx.stroke();}
}
function quad(x,y,z,r) {return [[x-r,y-r],[x+r,y-r],[x+r,y+r],[x-r,y+r]].map(([a,b])=>point(a,b,z));}
function block(t, z, h, r) {
  const low = quad(t.x,t.y,z,r), high = quad(t.x,t.y,z+h,r);
  const faces = [[high[3],high[2],low[2],low[3]],[high[2],high[1],low[1],low[2]]];
  const lit = t.id === selected;
  faces.forEach((f,i) => path(f, i ? "#102d29" : "#163d33", lit ? "#8fd5ad" : "#537c68", .7));
  path(high, lit ? "#5b977c" : "#386559", lit ? mint : "#86b59b", .85);

  // Recessed window strips follow the two facades.
  for(let level=4;level<h-2;level+=5.5) {
    for(let side=0;side<2;side++) {
      for(let col=0;col<4;col++) {
        const offset=-r+(col+.24)*2*r/4, end=offset+r*.28;
        const line=(v)=>side?point(t.x+r,t.y+v,z+level):point(t.x+v,t.y+r,z+level);
        const light=noise(t.id*19+level,side*4+col);
        path([line(offset),line(end)],null,light>.89?"#ffbf73":light>.59?"#85dfac":"#285645",1.25);
      }
    }
  }
}
function tower(t) {
  const u=Math.min(1, Math.max(0,(elapsed-.075*(t.x+t.y)) / 1.65));
  const growth=1-(1-u)**3, h=t.tall*growth;
  if(h<1) return;
  const r=.28+noise(t.x,t.y)*.11;
  if(t.id===selected){
    const open=ease((progress-.37)/.33);
    const sections=[[0,.32,r],[.32,.14,r*.91],[.46,.32,r],[.78,.22,r*.72]];
    sections.forEach(([base,part,radius],i)=>{
      const bottom=h*base+open*i*17;
      block(t,bottom,h*part,radius);
      if(i===1)path(quad(t.x,t.y,bottom+h*part,radius),"#976a32",amber,1);
    });
    return;
  }
  const setback = [0.44,0.76,0.59,0.89][t.id % 4];
  block(t,0,h*setback,r);
  block(t,h*setback,h*(1-setback),r*(.58+noise(t.y,t.x)*.19));
  if(t.id%3===0) {
    const top=point(t.x,t.y,h+10*growth);
    path([point(t.x,t.y,h),top],null,"#7ba893",.9);
    ctx.fillStyle=t.id===selected?amber:mint;ctx.fillRect(top[0]-1,top[1]-1,2,2);
  }
  if(t.id===selected) path(quad(t.x,t.y,h+2,r*.88),null,amber,1.6);
}
function streets() {
  path(quad(3.5,3.5,-7,4.26),"#0d1e1c","#37534a");
  path(quad(3.5,3.5,0,4.26),"#112a24","#648a73");
  for(let n=-.5;n<=7.5;n++) {
    for(const flip of [false,true]) {
      const road = v=>flip?point(v,n):point(n,v);
      const ends=[road(-.68),road(7.68)];
      path(ends,null,"#060e0f",7);path(ends,null,"#385449",.65);
    }
  }
  // Street lights illustrate activity. Only the callouts encode ancestry.
  for(let i=0;i<26;i++){
    const road=(i%8)-.5, pos=((elapsed*.65+i*1.38)%8)-.5;
    const [x,y]=i%2?point(road,pos,1):point(pos,road,1);
    ctx.fillStyle="#77bda8";ctx.fillRect(x-1.8,y-1,3.6,2);
  }
}
// A separate schematic is needed here: parentage is a relation, not tower height.
function drawAncestry(opacity){
  ctx.save();
  ctx.setTransform(canvas.width/width,0,0,canvas.height/height,0,0);
  ctx.translate(width/2,height/2);
  const unit=Math.min(width/560,height/340);
  ctx.scale(unit,unit);
  ctx.globalAlpha=opacity;
  const text=(str,x,y,color,align="center")=>{
    ctx.fillStyle=color;ctx.textAlign=align;
    ctx.font="15px ui-monospace,monospace";ctx.fillText(str,x,y);
  };
  const tile=(x,y,color)=>{
    path([[x-16,y],[x,y-8],[x+16,y],[x,y+8]],"#193a32",color,1.8);
    path([[x-16,y],[x,y+8],[x+16,y],[x+16,y+5],[x,y+13],[x-16,y+5]],"#10231f",color,1);
  };
  path([[-133,-12],[-133,21],[0,88]],null,"#7e988d",1.7);
  path([[133,-93],[133,21],[0,88]],null,amber,2.6);
  tile(133,-93,amber);tile(133,-12,amber);tile(-133,-12,"#9fb7ad");tile(0,88,amber);
  text("e100 patch",133,-115,amber);
  text("First parent",-156,-28,"#c9dbd1","right");
  text("384f1fcd",-156,-5,"#9db6a9","right");
  text("Second parent",109,-28,amber,"right");
  text("f6f3a488",109,-5,"#d8c8a4","right");
  text("Mainline merge",0,124,"#e3eee8");
  text(study.merge.oid.slice(0,8),0,145,"#a2bdb1");
  ctx.restore();
}
function draw(){
  if(!width || !height)return;
  ctx.setTransform(canvas.width/width,0,0,canvas.height/height,0,0);
  ctx.clearRect(0,0,width,height);
  const fit=Math.min(width/750,height/480);
  ctx.translate(width/2,height/2);ctx.scale(fit,fit);
  const zoom=ease(progress/.40),open=ease((progress-.37)/.33);
  const [fx,fy]=point(focus.x,focus.y,focus.tall*.5+open*26);
  const mag=1+zoom*(Math.min(3.5,365/(focus.tall+55))-1);
  const ancestry=ease((progress-.78)/.16);
  ctx.scale(mag,mag);
  ctx.translate(-(400+(fx-400)*zoom),-(245+(fy-245)*zoom));
  const backdrop=1-ease(progress/.42);
  ctx.save();ctx.globalAlpha=backdrop;
  if(backdrop>.005){
    for(let k=-9;k<=16;k++){
      path([point(-8,k),point(16,k)],null,"#2c48442e",.65);
      path([point(k,-8),point(k,16)],null,"#2c48442e",.65);
    }
    streets();
  }
  ctx.restore();
  for(const t of ordered){
    if(t.id!==selected && backdrop<.005)continue;
    ctx.globalAlpha=t.id===selected?1-ancestry:backdrop;tower(t);
  }
  ctx.globalAlpha=1;
  if(progress>.15 || elapsed>2.8){
    const [x,y]=point(focus.x+.32,focus.y,focus.tall*.46+17*open);
    ctx.globalAlpha=1-ancestry;
    const tag=(label,dx,dy,color)=>{
      ctx.lineWidth=1/mag;
      path([[x,y],[x+dx*.4,y+dy],[x+dx,y+dy]],null,color,1/mag);
      ctx.font=(13/mag)+"px ui-monospace, monospace";
      ctx.textAlign=dx>0?"left":"right";
      ctx.fillStyle=color;ctx.fillText(label,x+dx,y+dy-3/mag);ctx.textAlign="left";
    };
    tag(open>.5?"e100 / 042e2fb7":focus.day,36+12/mag,-11,amber);
  }
  ctx.globalAlpha=1;
  if(ancestry>0)drawAncestry(ancestry);

}
function loop(now){
  frame=0;
  if(last)elapsed+=Math.min(.1,(now-last)/1000);
  last=now;draw();schedule();
}
function schedule(){
  if(!paused && visible && !document.hidden && !frame)frame=requestAnimationFrame(loop);
}
function sync(){
  cancelAnimationFrame(frame);frame=0;last=0;
  motion.textContent=paused?"Play motion":"Pause motion";
  if(width)draw();schedule();
}
function resize(){
  width=canvas.clientWidth;height=canvas.clientHeight;
  if(!width || !height)return;
  const dpr=Math.min(devicePixelRatio,2);
  canvas.width=Math.round(width*dpr);canvas.height=Math.round(height*dpr);draw();
}
const chapters=[...document.querySelectorAll(".chapter")], steps=[...document.querySelectorAll("#steps button")];
const captions=["Tower height · daily commits, logarithmic scale","May 13 · one tower in focus","Cutaway · e100 driver patch","Ancestry · amber traces the patch through parent 2"];
let chapter=-1;
function updateStory(){
  const box=journey.getBoundingClientRect();
  const raw=clamp(-box.top/(box.height-journey.firstElementChild.offsetHeight));
  const next=Math.min(3,Math.floor(raw*3+.5));
  progress=reduced.matches?next/3:raw;
  if(next!==chapter){
    chapter=next;
    chapters.forEach((el,i)=>el.hidden=i!==next);
    steps.forEach((el,i)=>i===next?el.setAttribute("aria-current","step"):el.removeAttribute("aria-current"));
    document.querySelector("#caption").textContent=captions[next];
    document.querySelector("#position").textContent="0"+(next+1)+" / 04";
  }
  draw();
}
function go(i){
  const range=journey.offsetHeight-journey.firstElementChild.offsetHeight;
  window.scrollTo({top:journey.getBoundingClientRect().top+scrollY+range*i/3,behavior:reduced.matches?"instant":"smooth"});
}
steps.forEach((el,i)=>el.onclick=()=>go(i));
document.querySelector("#count").textContent=focus.count;
for(const kind of ["patch","merge"])document.querySelector("#"+kind+"Link").href="https://github.com/torvalds/linux/commit/"+study[kind].oid;
window.addEventListener("scroll",updateStory,{passive:true});
window.addEventListener("resize",updateStory);
motion.onclick=()=>{paused=!paused;if(paused)elapsed=Math.max(4,elapsed);sync();};
reduced.addEventListener("change",()=>{paused=reduced.matches;if(paused)elapsed=Math.max(4,elapsed);sync();});
new ResizeObserver(resize).observe(canvas);
new IntersectionObserver(entries=>{visible=entries[0].isIntersecting;sync();}).observe(canvas);
document.addEventListener("visibilitychange",sync);
resize();updateStory();sync();

import { PreviewInspectionTarget } from "@t3tools/contracts";
import * as Schema from "effect/Schema";
import type { CDPSession } from "playwright-core";

// An isolated world keeps page code from replacing DOM getters. Never read form values or descendant markup.
const INSPECT_VISIBLE_ELEMENT = `(x,y) => {
  if (!/^https?:$/.test(location.protocol) || x >= innerWidth || y >= innerHeight) return null;
  let element = document.elementFromPoint(x,y);
  for (let i=0; i<12 && element?.shadowRoot; i++) {
    const inner=element.shadowRoot.elementFromPoint(x,y);
    if(!inner||inner===element) break;
    element=inner;
  }
  if (!element || element.matches("iframe,object,embed") || element.isContentEditable) return null;
  const box=element.getBoundingClientRect();
  const left=Math.max(0,box.left), top=Math.max(0,box.top);
  const width=Math.min(innerWidth, box.right)-left, height=Math.min(innerHeight,box.bottom)-top;
  if (!(width>0 && height>0)) return null;
  const tagName=element.localName;
  const label=(node)=>{
    if(node.id && node.id.length<=120) return "#"+CSS.escape(node.id);
    let ordinal=1;
    for(let prev=node.previousElementSibling; prev && ordinal<=2048;prev=prev.previousElementSibling) ordinal++;
    return CSS.escape(node.localName)+(node.parentElement && ordinal<=2048?":nth-child("+ordinal+")":"");
  };
  const path=[];
  for(let n=element;n && path.length<5;n=n.parentElement) {
    const selector=label(n);
    path.unshift(selector);
    if(selector.startsWith("#")) break;
  }
  const style=getComputedStyle(element);
  const keys=["display","position","width","height","margin","padding","gap","flex-direction","align-items","justify-content","background-color","color","font-family","font-size","font-weight","line-height","border","border-radius","opacity"];
  const styles=keys.map((key)=>key+": "+style.getPropertyValue(key)+";").join("\\n");
  const attr=[];
  for(const name of ["id","class","type","role"]) {
    const value=element.getAttribute(name);
    if(value && value.length<=256) attr.push(name+'="'+value.replaceAll('&','&amp;').replaceAll('"','&quot;').replaceAll('<','&lt;').replaceAll('>','&gt;')+'"');
  }
  return {tagName, selector:path.join(" > "),htmlPreview:"<"+[tagName,...attr].join(" ")+">",
    styles,url:location.origin+(location.pathname.startsWith("/api/")?"/":location.pathname),
    rect:{x:left,y:top,width,height}, viewport:{width:innerWidth,height:innerHeight}};
}`;

const isInspectionTarget = Schema.is(PreviewInspectionTarget);
export const inspectElement = async (session: CDPSession, x: number, y: number) => {
  const { frameTree } = await session.send("Page.getFrameTree");
  const { executionContextId } = await session.send("Page.createIsolatedWorld", {
    frameId: frameTree.frame.id,
    worldName: "t3-preview-inspect",
  });
  const { result } = await session.send("Runtime.evaluate", {
    expression: `(${INSPECT_VISIBLE_ELEMENT})(${x},${y})`,
    contextId: executionContextId,
    returnByValue: true,
    timeout: 1200,
  });
  return isInspectionTarget(result.value) ? result.value : null;
};

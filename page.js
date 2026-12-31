const dialog=document.querySelector('dialog');
function switchPage(){
  const en=location.hash.startsWith('#en');
  document.documentElement.lang=en?'en':'ru';
  document.title=en?'Rich Browser — A quiet browser for Windows':'Rich Browser — браузер для Windows';
  const page=document.getElementById(en?'en':'ru');
  const target=document.getElementById(location.hash.slice(1));
  if(target&&page.contains(target))target.scrollIntoView({behavior:'instant'});
  dialog.querySelector('button').setAttribute('aria-label',en?'Close':'Закрыть');
}
for(const page of document.querySelectorAll('.page')){
  const menu=page.querySelector('.menu'),bar=page.querySelector('.topbar');
  const close=()=>{bar.classList.remove('open');menu.setAttribute('aria-expanded','false')};
  menu.onclick=()=>menu.setAttribute('aria-expanded',bar.classList.toggle('open'));
  document.addEventListener('click',event=>{if(!menu.contains(event.target))close()});
  document.addEventListener('keydown',event=>{if(event.key==='Escape'&&bar.classList.contains('open')){close();menu.focus()}});
  const scenes=page.querySelectorAll('.view'),controls=page.querySelectorAll('.switches button');
  controls.forEach((b,i)=>b.onclick=()=>{
    scenes.forEach((scene,j)=>{scene.hidden=i!==j;controls[j].setAttribute('aria-pressed',String(i===j))});
  });
  page.querySelector('.screen').onclick=()=>{
    const box=dialog.querySelector('div');
    box.innerHTML=page.querySelector('.view:not([hidden])').innerHTML;
    for(const node of box.querySelectorAll('source,img')){node.sizes='93vw';node.removeAttribute('loading')}
    dialog.showModal();
  };
}
dialog.onclick=event=>{if(event.target===dialog)dialog.close()};
addEventListener('hashchange',switchPage);
switchPage();

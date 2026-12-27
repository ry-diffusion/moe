// Before anything is drawn: the language of the browser, and what a machine, an invite or Moe brought here goes on to the page of the account.
document.documentElement.lang = navigator.language.toLowerCase().startsWith("pt") ? "pt-BR" : "en";
if (/^#(machine|code)=/.test(location.hash) || /[?&](app|said)\b/.test(location.search)) location.replace(`/account${location.search}${location.hash}`);
